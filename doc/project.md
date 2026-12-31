# プロジェクト構造

## 概要

炊紙（kashikishi）は三次元空間上でテキストを編集できるテキストエディタです。  
Rust & WebGPU(wgpu)で開発されており、従来のテキストエディタにはない滑らかな編集体験を提供することを目指しています。

## テストと性能調査

`mise r test` は `cargo test --all` を実行します。`mise.toml` の `rust` に `mr_boxington = true` を設定しているため、
`mise r` のタスクや `mise exec -- cargo` は mise ネイティブに Boxington (`mbx`) 経由で実行されます。
`mise` を通さずに `cargo` を呼ぶと Boxington を経由しません。
単体・結合テストと有効な doctest を含み、GPU が必要な ignored テストは別途実行します。

開発サイクル中の通常確認は `mise r build` を中心にし、変更箇所を直接検証できる場合は対象 crate や
テスト関数だけを実行します。各編集のたびに `mise r check` や `mise r test` を繰り返す必要はありません。
PR を作る前に `mise r check` でフォーマットと lint を確認し、変更の影響範囲に応じて全テストや E2E を追加します。
`mise r check` は `fmt`、`clippy`、`clippy-tests` を実行しますが、テスト本体は実行しません。

```powershell
mise r build
mise exec -- cargo test -p <crate名> <テスト関数名>
mise r test
mise exec -- cargo test --workspace --doc  # 有効な doctest のみ実行
mise exec -- mbx analyze         # 直近ビルドの未キャッシュ原因・クリティカルパス
mise exec -- mbx explain --last  # 再ビルドせず、直近のキャッシュミス・bypass を確認
mise exec -- mbx stats --json    # キャッシュ統計（累積値）
```

doctest は `stroke_parser` に1件、`tagbase_memo` の README に2件あり、すべて `no_run` です。
サンプルコードがコンパイルできることだけを検証し、実行はしません。
doctest がない13クレートでは、空の検出処理を省くため `[lib] doctest = false` を設定しています。
これらのクレートに doctest を追加するときは、その `Cargo.toml` の設定を削除または `true` に変更し、
コードブロックを `no_run` にしたうえで `mise exec -- cargo test -p <クレート名> --doc` で確認してください。

`stats` はテスト関数の実行時間ではなく、コンパイルキャッシュの統計です。
変更前後の差分で読み、`analyze` と `explain --last` は調査したいビルドの直後に実行します。
Cargo の `Finished ... in ...` はビルド部分だけで、テスト・doctest やラッパーの起動時間は含みません。
テストハーネスの `finished in ...` にも doctest 自体のコンパイル時間は含まれません。

PowerShell で全体時間を測る場合は、初回のビルドと変更なしの再実行を分けます。
ログの行ごとに時刻を付けたり `Tee-Object` に通したりすると出力処理の時間も増えるため、
同じ出力方法で複数回比較してください。

```powershell
Measure-Command { mise r test *> $env:TEMP\kashikishi-test.log }
# ビルドだけを測る（テストと doctest は実行しない）
Measure-Command { mise exec -- cargo test --all --no-run *> $env:TEMP\kashikishi-test-build.log }
# Boxington を経由しない場合との比較（rustup run はツールチェーンの cargo を直接呼ぶ）
Measure-Command { mise exec -- pwsh -NoProfile -c 'rustup run $env:RUSTUP_TOOLCHAIN cargo test --all --no-run' *> $env:TEMP\kashikishi-test-cargo.log }
```

### 2026-11-14 の Windows での調査

- 変更なしの `mise r test` は修正前が約 18.7〜19.0 秒、修正後が約 12.9〜13.5 秒。
  計測時のログ出力方法・マシン負荷に依存する値で、クリーンビルドの時間ではありません。
- 文字幅テストがプロセス全体のロガーを強制的に DEBUG にし、並列実行中の他のテストからも
  1 万行以上を出力していました。`is_test(true)` によるキャプチャと通常のログレベルに変更しました。
  `RUST_LOG=debug` でも成功したテストのログはキャプチャされ、失敗時の診断出力は維持します。
- 時計テストの実時間での 1 秒待機を廃止しました。グローバル時計を変更せず個別の時計を使い、
  System / Fixed / StepByStep の振る舞いを assertion で検証します。
- ウォームビルドは約 1.5〜1.8 秒。`--no-run` の比較では、Boxington 経由にすると
  起動などで約 3.4 秒増えました。ただし再ビルド時のキャッシュ効果とトレードオフなので、
  既定のタスクからは外していません。
- `mbx analyze` は通常の再実行で `rustdoc` をキャッシュ対象外と報告しました。
  調査時の `0 hits, 0 misses, 15 bypassed` はキャッシュ破損ではなく、doctest 処理によるものです。
- 追加調査では、3件の実行対象が2クレートに存在し、残る13クレートには doctest がありませんでした。
  空の13クレートでのみ doctest を無効にした結果、ウォーム状態の `mise r test` は
  変更前の約 14.9 秒から変更後の約 10.7〜12.1 秒になり、`rustdoc` の bypass は15から2になりました。
  時間はマシン負荷に依存します。また、設定変更直後はクレートの再ビルドが発生します。

## アーキテクチャ

このプロジェクトはRustのワークスペース構成を採用し、機能ごとに独立したクレートで構成されています。以下に主要なクレートとその役割を示します。

三次元空間で UI 要素を設計・配置するときの原則、コンポーネントの選び方、実装チェックリストは
「[空間 UI ガイドライン（ドラフト）](spatial-ui-guidelines.md)」を参照してください。

### デスクトップでの GPU デバイス喪失

`wgpu device lost` を受け取ったら、イベントループは古いデバイスでの描画や入力処理を止め、
同じウィンドウ用の Surface・Device・Queue と描画パイプラインを再生成します。
文書、編集中の状態、設定はそのまま維持します。登録済みのグリフと SVG は再登録し、
描画インスタンスは次回の更新時に CPU 側のデータから新しいデバイスへ転送します。
`Surface validation error` だけではデバイス喪失と判断しません。

再初期化に失敗した場合、または最初の描画までに再度の喪失や Surface の検証エラーが発生した場合は、
自動再試行を止めてウィンドウタイトルとログで通知します。ウィンドウを閉じると通常の終了時保存を行います。
Windows では `cargo test -p ui_support lost_device_recovers_without_resetting_editor -- --ignored`
で、`Device::destroy()` を使った復旧を検証できます（実機でのスリープ復帰とは別のテストです）。

## 主要クレート

### クリックによるキャレット移動

`world:move-to-click` は描画対象の文書をまたいで、画面内に投影された文字の基準点とクリック位置の
物理ピクセル距離を比較します。文書の中心位置は使わず、別の文書の文字が最寄りなら、
同じクリックでフォーカスとキャレットを移動します。分割表示では表示中のペインのみ、
モーダル表示中は最前面のモーダルのみを対象にします。

`SelectBox` は項目の行にマウスを重ねると選択を移動し、クリックすると Enter と同じく
選択した項目のアクションを実行します。絞り込みや一覧の表示開始位置を考慮し、
ホバーだけでは一覧をスクロールしません。タイトル・検索欄・項目領域外では実行しません。
ファイル選択画面も同じ操作に対応します。

### 複数選択 UI

`ui_support::ui::SelectBox::new_multi_select` は既存の `SelectOption` を使う複数選択モードです。
引数は `new` と同じく、コンテキスト・タイトル・選択肢・初期絞り込み文字列です。
アクション名を表示・検索対象にしない場合は `new_multi_select_without_action_name` を使います。
単一選択の既存コンストラクタの動作は変わりません。

- 初期状態は全項目未選択で、`[ ] 選択肢` / `[x] 選択肢` と表示します。
- 上下移動で注目項目を移動し、Space または項目クリックでチェックを切り替えます。ホバーは注目項目の移動のみです。
  チェックの切り替えでは、表示中の範囲を保ったまま、その項目の印だけを更新します。
- 文字入力で絞り込めます。絞り込み・スクロール後もチェックを保持します。
  Space はチェック切り替え専用ですが、複数語を含む文字列の貼り付けや初期絞り込みは利用できます。
- Enter でモーダルを一度閉じ、非表示の項目も含め、選択項目の `actions` を元の項目順・各項目内の定義順に送信します。
  未選択なら何も実行せず閉じます。
- キャンセル（`edit:unmark`）ではアクションを実行しません。`without_cancellable` も利用できます。

`new_multi_select_with_confirmation` は、初期チェック状態を指定し、確定時に全選択項目を
一つのアクションで扱うための API です。確定用の関数は元の項目順のインデックスを受け取ります。
未選択なら空のインデックス列を渡し、キャンセルでは呼び出しません。

### IME 候補ウィンドウの位置

`Model::ime_cursor_area` はキャレット領域をワールド座標で返します。値はアニメーション
途中の値ではなく目標値（アニメーション完了後の位置）で計算します。キャレットは幅を
持たず挿入位置に置かれるので、領域は挿入位置を通る幅 0 の矩形（横書きでは行の高さ、
縦書きでは列の幅）です。縦書きでは候補ウィンドウが入力中の列に重ならないよう、
`TextEdit` が領域を列の幅分右にずらし、
さらに投影後のスクリーン座標で 30 物理ピクセル右にずらします（`ImeCursorArea::screen_offset`）。
`World::cursor_position` はその中心位置、`World::ime_request` はカメラで投影した
ウィンドウ内の物理ピクセル領域を返します。モーダル表示中は最前面の入力先、
分割表示中はフォーカス側の文書を使います。

変換中（空でない preedit がある間）は、未確定文字列に合わせて候補ウィンドウが
動くと選びにくいため、`ImeCursorAnchor` が変換開始時のキャレット領域を保持します。
保持はワールド座標で行い、毎回現在のカメラで投影するので、スクロールしても開始位置の
文字に追従します。空の preedit・確定・IME の有効化/無効化で保持を解除します。

`ImeCursorAnchor` は `ui_support` の `RenderState` が持ちます。`SimpleStateCallback::world` が
返す World を使い、IME のウィンドウイベントと Action をコールバックへ渡す前に観測します。
コールバック側で IME 位置を扱う必要はありません。
算出した領域はウィンドウ層で `Window::request_ime_update` に渡します。入力処理後と描画更新後に
領域を確認するため、カーソル移動・カメラ移動・ズーム・リサイズにも追従します。
通知は領域が変わったときだけ送ります。領域は物理座標なので DPI の二重変換はしません。
入力先がない World は従来の下部中央の配置を使います。
`SimpleStateCallback::world` を実装しない（`None` を返す）場合も従来の配置を維持します。
画像生成・ヘッドレス実行ではウィンドウがないため IME 通知は適用しません。

### kashikishi（メインアプリケーション）
- **パス**: `kashikishi/`
- **役割**: メインの実行ファイルとなるアプリケーション
- **対応 OS**: Windows、macOS、Linux。`wasm32` は対象外（ワークスペース内の Web 向けサンプルは別）。
- **依存関係**: 他の全てのクレートを統合し、最終的なテキストエディタを提供
- **メモモード**: 開始画面から従来の `CategorizedMemosWorld` と `TagbaseMemosWorld` を選択可能。タグメモは `~/kashikishi-docs` を保管庫として使用する。

#### 操作の記録と E2E テスト

`kashikishi record <PATH>` で起動すると、操作（`stroke_parser::Action`）を記録できます。
`action-recorder:stop-record` を実行すると、記録を `<PATH>` に JSON Lines で保存します。

`kashikishi test --scenario <PATH>` は、シナリオ（同じ JSON Lines 形式）をウィンドウなしで再生します。
固定時計、埋め込みフォント、デフォルト設定、一時データディレクトリを使うので、起動直後の状態から毎回同じ結果になります。
シナリオ中の `action_recorder:snapshot` の時点で、`<名前>.png`（描画結果）と `<名前>.txt`（ワールドの論理状態）を `--snapshot-dir`（既定は `target/e2e/<シナリオ名>`）に保存します。
終了コードは `0` が成功、`1` がシナリオのエラー、`2` がタイムアウト、`3` が panic です。
`--headed` を付けると、シナリオをウィンドウで実時間で再生します。シナリオを書くときの目視確認用で、スナップショットは撮りません（`--snapshot-dir`、`--frame-ms`、`--max-frames` は無視します）。
その他のオプションは `kashikishi test --help` を参照してください。

```jsonl
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"01_start"}]}
{"Command":["edit","return","None"]}
{"ImeInput":"こんにちは"}
{"Command":["system","exit","None"]}
```

- `action_recorder:wait` は固定時計で指定したミリ秒だけ待ちます。アニメーションが落ち着くよう、スナップショットの前に入れます
- `action_recorder:pointer`（例 `{"Command":["action_recorder","pointer",{"Point":[610.0,300.0]}]}`）はヘッドレス実行でマウスポインタの位置（ウィンドウ左上原点の物理ピクセル）を指定します
- シナリオの末尾に `system:exit` がなければ自動で追加します
- 日付の挿入やクリップボードなど、環境に依存する操作はシナリオで使わないでください
- psychedelic などの演出が使う乱数 (`font_rasterizer::random::rng`) は、ヘッドレス実行では固定シードになるので、シナリオで使っても毎回同じ結果になります

E2E テストは `kashikishi/e2e/scenarios/*.jsonl` を再生し、`kashikishi/e2e/snapshots/<シナリオ名>/` の期待値と比べます。
テキストは完全一致、画像は許容誤差付きで比べ、不一致の画像は `target/tmp/e2e/` に `*.diff.png` を出力します。
各スナップショット直前 30 フレームの実時間（FPS・平均・最大）は `performance.log` に追記され、標準エラーにも出力されます。GPU がタイムスタンプクエリに対応していれば、レンダーパスごとの GPU 時間の平均（`gpu_paths_ms` など）も記録します。実行マシンで大きく変わるため比較対象にはしません。`cargo test -p kashikishi --test e2e_scenarios -- --ignored --nocapture` で実行するとシナリオごとに表示されます。
GPU が必要なため通常の `cargo test` では実行されません。

```powershell
mise r e2e         # 期待値と比較する
mise r e2e-headed  # 各シナリオをウィンドウで再生して目で確認する（比較はしない）
mise r e2e-update  # 期待値を更新する（差分を目で確認してからコミットする）
mise r e2e-select         # 実行するシナリオをターミナルで選んでから期待値と比較する
mise r e2e-headed-select  # 選んだシナリオをウィンドウで再生する
mise r e2e-update-select  # 選んだシナリオの期待値だけを更新する
```

紹介動画用のシナリオ `kashikishi/demo/introduction.jsonl` もあります。E2E の対象ではなく、スナップショットも持ちません。
解説文をメモに入力しながら主な機能を順に実行します（約 2.5 分）。

```powershell
mise r demo        # 紹介シナリオをウィンドウで再生する
```

### font_rasterizer（フォントレンダリング）
- **パス**: `font_rasterizer/`
- **役割**: フォントのラスタライゼーションとレンダリング処理
- **特徴**: WebGPU(wgpu)を使用したGPUベースのフォント描画
- **ライブラリタイプ**: `cdylib`、`rlib`（WebAssemblyにも対応）

#### 描画方式

描画は **Windfoil** に統一しています。有向二次ベジェ曲線を storage buffer に格納し、
水平バンドと解析的な曲線積分で被覆率を計算します。距離依存の変形は compute による曲線の事前投影を使わず、
グリフを 12×12 の変形格子メッシュとして描き、fragment shader で補間された局所座標を Newton 法で補正してから同じバンド積分を行います。
写像が折り返す部分は重なった層をそれぞれ描画します。
通常画面とモーダルは同じ render pass と resolve で合成します。
通常モデルを奥から手前へ描画した後、モーダルを追加順に重ねます。
モーダルの Surface はテーマ背景色・不透明度 90% とし、専用テクスチャや背景ぼかしは使用しません。
閉じたモーダルは操作対象からすぐに外れ、背景・枠・文字が元の重なり順のまま 500ms でフェードアウトします。
`StackLayout` の Surface は枠線と同様に子要素間の余白も含むレイアウト全体を一枚で覆います。
Surface の設定は子要素へ伝播せず、子要素が個別に持つ Surface は維持します。
Surface は枠線の線幅の内縁（bound の 17/18 セル外側）まで広げます。
Border が `None` / `Rounded` のときは角丸枠線と同じ半径 4/9 セルの角丸、`Square` のときは四角形にします。
`StackLayout` は Surface があれば枠線がなくても bound に外側 1 セル分を含め、カメラが背景面まで収めます。

Legacy の描画実装・専用シェーダー・頂点/インデックス GPU バッファと、
描画方式の切り替え UI・アクション・`RenderingBackend`・`new_with_backend` 系 API は廃止しました。
既存設定の `rendering_backend`（`Legacy` / `Windfoil`）は読み込み時に無視され、
他の設定を維持したまま Windfoil を使用します。再保存時にこの項目は出力しません。

`RasterizerPipeline::new` と `RasterizerRenderrer::new` は常に Windfoil を使用します。
PNG 出力には `render_vector_vertex_to_png` またはその非同期版を使用します。
字形と SVG の CPU 側の三角形データは維持し、輪郭辺から曲線を復元します。
GPU 曲線バッファは字形・SVG の登録時に生成し、失敗は登録元へ返します。
WebAssembly でも storage buffer を使用できる WebGPU の default limits を要求します。

GPU 回帰テストは通常のテストでは無効化されているため、必要に応じて次を実行します。

```powershell
cargo test -p font_rasterizer windfoil_ --lib -- --include-ignored
cargo test -p font_rasterizer --features cache cached_legacy_geometry_preserves_windfoil_curves --lib
```

#### フォントキャッシュ

ネイティブ版の `cache` feature（炊紙では有効）は、表示に必要になった文字の輪郭変換結果を
`cache_dir/kashikishi/glyph_cache_*.redb` にバイナリで永続化します。
ASCII・かな・第一水準漢字を含め文字種による制限はありません。
起動時に全字種を事前生成する方式ではなく、初めて使う文字だけを計算します。
縦書き専用グリフも保存し、GPU バッファは起動ごとに再構築します。
WebAssembly と feature 無効時は従来どおり必要時に変換します。

同一フレームの文字要求をまとめ、キャッシュも一括読み取り・一括コミットします。
シェーピング用フォントはキャッシュミス時にだけ初期化し、文字ごとのフォント全体の複製を避けます。
キャッシュの識別にはフォント本体・順序・face index・名前・ASCII 上書きの有無・
輪郭デバッグ設定・形式バージョンを含めます。変換ロジックや保存形式を変える際は
`font_rasterizer/src/glyph_cache.rs` の `CACHE_VERSION` を更新してください。
旧キャッシュは再利用せず、破損エントリや I/O エラーは警告を記録して通常の変換に戻します。
`--clear-glyph-cache` で旧形式を含むグリフキャッシュを削除できます。

2026-12-03 の Windows 開発ビルドで、ASCII・かな・記号・漢字の116字は
初回変換・保存が約255ms、DBを開き直した後の再利用が約7msでした。
DBオープン・GPU転送・描画・起動全体の時間を含まない参考値です。
再利用時にシェーピング用フォントが初期化されないことと、縦横の曲線が一致することもテストしています。

```powershell
cargo test -p font_rasterizer --features cache cached_characters_skip_conversion_after_reopen -- --nocapture
```

### text_buffer（テキスト管理）
- **パス**: `text_buffer/`
- **役割**: テキストデータの格納と操作を担当
- **機能**: 
  - テキストバッファ管理
  - エディタ機能
  - カーソル（キャレット）制御
  - 文字種判定

### font_collector（フォント収集）
- **パス**: `font_collector/`
- **役割**: システムフォントの検索と収集
- **機能**: OS別フォントの自動検出とロード

炊紙は `cache_dir/kashikishi/font_names.json` にフォント名の解析結果を保存します。
パス・サイズ・更新時刻で検証するため、追加・削除・更新されたフォントは次の一覧取得で反映されます。
同一プロセス内ではファイル一覧とスタンプが同じなら解析済みカタログも共有します。
各フォント名のログは DEBUG、一括取得の時間とキャッシュヒット数は INFO に出力します。
名前抽出方法を変更する際は `font_collector/src/name_cache.rs` の `CACHE_VERSION` を更新してください。

Windows のシステムフォント220名の計測例は、初回約262ms、別コレクターによる
ディスクキャッシュ再利用が約17ms、同一コレクターでの再取得が約1msでした。
フォント数やファイルシステムキャッシュによって変わります。

```powershell
cargo test -p font_collector font_list_cache_timings -- --ignored --nocapture
```

### stroke_parser（入力解析）
- **パス**: `stroke_parser/`
- **役割**: キーボードとマウス入力の解析と処理
- **機能**: 
  - キー入力の処理
  - マウスアクションの処理
  - 入力ストロークの解析
  - `ActionStore::set_current_namespaces` による有効なコマンド名前空間と優先順位の指定。同一キーは名前空間の指定順、同一名前空間内は登録順で解決する
  - キーボード・マウス・ストローク継続判定に同じ名前空間条件を適用し、条件変更時は入力途中のストロークを破棄する。未設定時は従来互換、空リストはコマンド無効、`clear_current_namespaces` で制限解除

炊紙では `ModalWorld::command_namespace` がモード固有の名前空間を返し、起動時とモード切り替え時に共通名前空間より優先して有効化する。カテゴリーメモは `categorized-memo`、タグメモは `tagbase-memo` を使用し、保存などの共通操作は `kashikishi` に残す。
タグメモでは `C-x C-f` が `tagbase-memo:open-memo-ui` になり、表示中のメモ（番号付き）と表示していないメモ（`未表示:`）を `world:switch-model` と同じ形式のダイアログで選べる。表示していないメモは末尾に追加してから切り替えるため、分割表示中はフォーカス中の Pane に表示される。

### ui_support（UI支援）
- **パス**: `ui_support/`
- **役割**: ユーザーインターフェースの支援機能
- **依存関係**: `nenobi`（外部ライブラリ）を使用

#### WorldLayout の 2 Pane

`WorldLayout::Split(Direction)` は、単一カメラの3D空間に2文書を配置します。
`Vertical` は左右分割、`Horizontal` は上下分割で、縦書き・横書きとは独立しています。
2文書のサイズと間隔を含めた領域を画面へフィットさせます。固定 viewport や文書の複製は行いません。
左右分割で `world:fit-width` / `world:fit-height` を選んでいるときは、フォーカス側の文書の高さを保ったまま、もう一方の文書を上下にずらしてそのカーソルが画面の中心の高さに来るようにします。
全体表示（`world:reset-zoom`、分割直後）では倍率が変わり続けないよう、2文書の中心の高さを揃えて並べます。
このとき上下方向の表示位置はフォーカス中の文書の範囲で決めるため、
分割していないときと同様に、フォーカス中の文書の上端・下端付近ではカーソルを画面中央へ寄せません。

- `C-x 2` / `world:split-horizontal`: もう一方の文書を選択して上下分割
- `C-x 3` / `world:split-vertical`: もう一方の文書を選択して左右分割
- `C-x o` / `world:look-other-pane`: 配置を維持して Pane のフォーカスを切り替え
- `C-x b` / `world:switch-model`: 文書を選択し、フォーカス中の文書（分割中はフォーカス側 Pane の文書）と切り替え
- `C-x 1` / `world:unsplit`: 分割を解除し、現在の文書へフィット
- `world:change-layout-ui`: 直線・円・左右分割・上下分割を選択

選択画面は Enter で確定、`C-g` でキャンセルします。別文書が必要なので、2文書以上を開いてください。
分割中はフォーカスがある文書に `ThemeBackgroundHighlight` の Surface を付けて区別します。Border はユーザー設定を維持します。
フォーカス文書が元々 Surface を持つ場合は強調中だけ置き換え、フォーカス移動・分割解除・文書を閉じたときに元の設定へ戻します。
分割中も次／前の文書操作は全文書を巡回し、非表示の文書へ移動すると操作中の Pane の文書を置き換えます。
表示中のもう一方の文書へ移動した場合は、配置を維持してフォーカスだけを切り替えます。
`world:switch-model` でもう一方の Pane の文書を選んだ場合は、2つの Pane の文書を入れ替えます。
クリックの対象と通常描画は表示中の2文書に限定されます。
文書の編集・カーソル移動・サイズ変更・ウィンドウのリサイズ時は、分割中に直近で選んだフィット方法
（`world:reset-zoom` / `world:fit-width` / `world:fit-height`、分割直後は全体表示）で2文書全体へ再フィットします。
画面に収まらない方向はフォーカス中の文書のカーソルに追従します。
削除により文書が1つ以下になると直線レイアウトへ戻ります。
アクション再生では `world:split-horizontal` / `world:split-vertical` / `world:switch-model` に文書インデックス
（0始まりの文字列）を渡すと、選択画面を開かず実行できます。

### highlighter（シンタックスハイライト）
- **パス**: `highlighter/`
- **役割**: シンタックスハイライト機能
- **機能**:
  - Arborium（tree-sitter互換API）ベースの構文解析
  - 複数言語対応（Markdown、Rust、Java、Go、JSON、Bash）
  - 設定可能なハイライトカテゴリ定義
- **設定ファイル**: `asset/` ディレクトリ内のJSON形式定義ファイル
- **特徴**: 言語ごとの構文要素を柔軟にカテゴライズして色付け可能

### markdown_heading_splitter（Markdown見出し分割）
- **パス**: `markdown_heading_splitter/`
- **役割**: Markdown文書を見出し単位のセクションへ分割
- **機能**:
  - Arborium の Markdown grammar を用いた見出し抽出
  - ATX見出し（`#`）とSetext見出し（`===` / `---`）の両対応
  - 見出しレベル（H1〜H6）と本文ペアの返却
- **主な公開API**:
  - `split_headings(markdown: &str) -> Vec<(Heading, String)>`
  - `Heading::level()` / `Heading::title()`
- **利用箇所**: `kashikishi/src/world/markdown_presentation_world.rs` でMarkdownプレゼンテーション表示時の分割処理に利用
- **補足**: セクション本文は前後空白をトリムして返却され、見出しが存在しない文書は空配列を返す

### tagbase_memo（タグベースのメモ保管庫）
- **パス**: `tagbase_memo/`
- **役割**: Markdown と YAML front matter によるメモの永続化
- **機能**:
  - メモの作成・取得・更新・削除、作成日時順の一覧取得
  - タイトル・本文の検索、複数タグの AND 絞り込み、非表示タグ
  - 一時ファイルを使った保存、パス付きのエラー通知
- **補足**: GUI への組み込みと旧形式からの移行は未対応
- **利用方法**: [クレート README](../tagbase_memo/README.md)

## 支援・実験的クレート

### rokid_3dof（3DOF制御）
- **パス**: `rokid_3dof/`
- **役割**: 3自由度（3DOF）デバイスの制御
- **特徴**: HID API を使用したハードウェア連携
- **依存関係**: `hidapi`、`vqf-rs`（姿勢推定）

### ttf_overlap_remover（フォント最適化）
- **パス**: `ttf_overlap_remover/`
- **役割**: TTFフォントの重複除去と最適化
- **依存関係**: `rustybuzz`、`tiny-skia-path`

### font_rasterizer_example（サンプル）
- **パス**: `font_rasterizer_example/`
- **役割**: font_rasterizerクレートの使用例
- **特徴**: WebAssembly向けのビルド対応

## サンプルコード

### sample_codes/
- **showcase/**: プロジェクトのデモンストレーション
- **apng_gen/**: APNG生成ツールのサンプルコード
- **win_hello/**: Windows向けのHello Worldサンプル

## ドキュメント・リソース

### doc/
- **assets/**: ドキュメント用の画像・リソースファイル
- **memo/**: 開発メモ

### fonts/
- システムフォントの補完用フォントファイル
- `BIZUDMincho-Regular.ttf`: BIZ UDMincho フォント
- `NotoEmoji-Regular.ttf`: Noto Emoji フォント (白黒の絵文字。既定)
- `NotoColorEmoji-COLRv1.ttf`: Noto Color Emoji の COLRv1 版 (カラー絵文字。設定 `color_emoji` またはコマンド `system:change-emoji-font-ui` で切り替え)

### site/
- **役割**: mdBook を使用したドキュメントサイト
- **設定**: `book.toml` で日本語対応設定

## ビルド・開発環境

### 設定ファイル
- `Cargo.toml`: ワークスペース設定とメンバー定義
- `mise.toml`、`mise.debug.toml`: 開発環境管理。Rust ツールチェインのバージョン・コンポーネント・ターゲットも
  `mise.toml` の `rust` で固定し、`rust-toolchain.toml` は置かない。ローカル・CI ともに `mise r` のタスク経由でビルドする

### スクリプト
- `build-sites.sh`: サイトビルドスクリプト
- `dev-sites.sh`: 開発用サイトサーバー起動
- `release.sh`: リリース用ビルドスクリプト

## 技術スタック

- **言語**: Rust (Edition 2024)
- **グラフィックス**: WebGPU (wgpu)
- **ウィンドウ**: winit
- **フォントレンダリング**: 自前実装 + GPU処理
- **入力処理**: winit + 独自解析エンジン
- **3D数学**: glam
- **シリアライゼーション**: serde

## 設計思想

1. **モジュラー設計**: 機能を独立したクレートに分離
2. **GPU活用**: 高性能なレンダリングのためのWebGPU使用
3. **クロスプラットフォーム**: WebAssembly対応を含む
4. **アニメーション重視**: 滑らかなユーザーインターフェース
5. **3D空間**: 従来の2Dテキストエディタの概念を拡張

このアーキテクチャにより、従来のテキストエディタとは異なるユーザーエクスペリエンスの提供を目指しています。
