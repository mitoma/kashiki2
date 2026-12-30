# グリフ間モーフィング（GPU・イージング）計画: CPU でペア付けしない方式

## 問題と方針

2 つのグリフ A→B を、輪郭の制御点を補間して変形させたい。
ペアごとの CPU 前処理（輪郭マッチング等）は行わず、**各グリフのパス登場順と、パス内の曲線 index によるルールで GPU 側がその場で対応付けて** `mix(A_i, B_i, t)` する。
t はインスタンスごとのモーフ専用イージングで VS が計算する。

スコープ: font_rasterizer に仕組み（API・シェーダー）を作り、font_rasterizer_example で動作確認するまで。

## 成立条件（なぜ index ペアで描けるか）

Windfoil の被覆率は曲線ごとの符号付き積分なので、登録時の各グリフを閉じたパスごとの曲線集合に分割する。
- 各パスが閉じた曲線列（A_i.end == A_{i+1}.start、末尾 end == 先頭 start）なら、
  同じ登場順のパスに対し、曲線数が同じ場合は `C_i = mix(A_i, B_i, t)` も閉じる。
- 足りない側は「退化曲線（始点=制御点=終点）」で埋める。その座標は対応元の曲線の制御点重心にする。
  退化曲線は始点で被覆率に寄与せず、補間時は対応元の重心から相手の曲線へ広がる。
  重心への退化で隣接曲線間に隙間ができるため、FS では隙間を直線で閉じてから積分する。
  t=0/1 では重心へ向かう往復線が逆向きになり打ち消し合う。
- 対応する index のパスが片側にしかない場合は、存在する側のパスの開始点を退化曲線として補間する。
  そのため、余分なパスは自身の開始点から展開し、開始点へ収束する。パス間にブリッジは作らない。

## 対応付けルール（GPU）

まずパスを登場順に対応付ける。対応した各パスについて、長い方の曲線数 m、短い方 n とする。index j (0..m) に対して:
- **比例配分（既定案）**: k = floor(j·n/m)。j が k に最初に対応する index なら短い側の曲線 k、そうでなければ曲線 k の制御点重心に退化した曲線。
  追加曲線が輪郭全体に分散し、末尾に偏らない。O(1) で計算できる。
- **末尾パディング**: j < n なら曲線 j、それ以外は最後の曲線の制御点重心に退化。最も単純。
- 定数/フラグで切り替えられるようにし、example で見た目を比較して既定を決める。

## 設計

### 1. 登録時のパス分割（`windfoil.rs`、グリフ単位・相手非依存）
- `VectorVertex::curves()` を end==start で輪郭へ分解し、曲線列と各パスの `curve_offset / curve_count` を作る（単調分割はしない）。
- 既存の paths bind group layout に binding 3（曲線列）と binding 4（パス範囲）を追加する。
  header に `morph_path_count` を追加し、Rust `Header` と WGSL `WindfoilHeader` の整列を一致させる。
- 通常描画は従来どおり単調片＋バンドを使い、結果・性能は変えない。

### 2. インスタンスのモーフ専用時間・イージング
- `InstanceAttributes` に `morph: Option<MorphTiming { start_time, duration, easing }>`（easing は既存 easing ビットと同じ表現）。
- `InstanceRaw` に `[u32; 3]` を追加し location 15 の `Uint32x3` で渡す。既存モーションと独立に進行し、併用できる。

### 3. シェーダー（`windfoil.wgsl`）
- 新しい pipeline: layout = [group0 uniforms, group1 = A の paths, group2 = B の paths]。entry は `vs_windfoil_morph` / `fs_windfoil_morph_{non_zero,even_odd}`。
  （group2 を参照する関数を通常 entry から呼ばないように分ける。）
- 共通化のリファクタ: VS 本体と warp メッシュ生成は bounds を引数で受け取る。FS は「局所座標とフットプリントを求める部分」と「積分部分」に分け、
  通常は `winding_integral`、モーフは `morph_winding_integral` を呼ぶ。bounds は A/B の和集合。
- `morph_winding_integral`: path 0..max(path_count) の外側ループと、各パスの j=0..m の内側ループを使う。
  パスが片側にしかなければ相手パスの開始点から退化させ、実在する両パスではルールで A/B の曲線を取って `mix` → y 範囲で早期 `continue`
  → x/y の極値で最大 3 片の単調片に分割 → 既存 `piece_integral` を適用。AA なし用の `morph_winding_sample` も同様。
- バンドは使わない（ペア後の y 範囲は相手次第で事前計算できない）。一時的なアニメーション用途として許容し、重ければ後述の最適化を検討。

### 4. 公開 API / 描画
- `GlyphInstances` に `morph_from: Option<char>` を持たせる（例 `GlyphInstances::new_morph(from, to, device)`）。両 char は通常どおり `append_chars` で登録するだけ。
- `RasterizerRenderrer::render_many`: モーフ用インスタンスはモーフ pipeline に切り替え、A/B の layer0 の bind group を group1/2 にセット。
- 単色グリフのみ対象。どちらかが複数レイヤー（カラー絵文字）なら通常の B 描画にフォールバック。
- t=0 で A、t=1 で B に一致。終了後は通常の `GlyphInstances(B)` へ移すことを呼び出し側の責務としてドキュメント化。

### 5. 動作確認
- example にデモ（`A→B`, `1→2`, `i→o`, `あ→ア`, 画数差の大きい漢字）とイージング・ルール切り替えキーを追加して目視確認。
- ユニットテスト: CPU 側で同じパス対応ルールを再現し、未対応パスがその開始点へ退化すること、
  パス内の不足曲線が対応曲線の重心へ退化すること、t=0/1 で元の各パスを再現することを検証。

### 6. ドキュメント
- `doc/ai-agent/plans/plan-glyphMorph.md`、`doc/llm-wiki/concepts/text-rendering-pipeline.md` を更新。

## 考慮点・リスク
- 見た目は対応付けの質に依存する。index ペアは輪郭の対応が意図と一致しないことが多く、途中は「渦を巻く」ような変形になりやすい（演出として許容できるかは example で確認）。
- パスの対応は登場順のみで、フォント間の輪郭順が大きく異なる場合は途中形状の見た目が意図に合わないことがある。
- バンドなしの全曲線ループは画数の多い漢字で重い。必要なら後で「ペア単位の y 範囲バンドを compute shader で作る」等で最適化する。
- モーフ用曲線列とパス範囲バッファの追加で全グリフの GPU メモリが少し増える（曲線 24B × 曲線数＋パス 8B × パス数）。
- `InstanceRaw` が +12B 増える。
