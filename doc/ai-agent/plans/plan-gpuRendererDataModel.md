# GPU レンダラー改修 Phase 1：既存レンダラー調査と結論（#151）

NoGraphicsAPI の設計思想（GPU 上のデータを Offset / Index で参照する）を参考にした改修の調査結果。

## 0. 結論（取り込まない）

**NoGraphicsAPI を参考にしたレンダラー改修は、現時点では取り込まない。** コードは変更していない。

根拠:

- 現行 Windfoil は 1 パスで全グリフを描画し、インスタンスは文字ごとの Buffer に差分更新で保持している。定常時の GPU への書き込みは 384 byte/フレーム、Buffer 生成は 0 で、すでに GPU データ中心の設計に近い（§2.2）。
- 負荷試験（50 モデル・約 1 万文字、draw 約 1,200 回）でも、release ビルドで 1 フレーム 5〜6 ms（GPU 時間 1〜2 ms）に収まる（§5.8）。
- 低リスク候補 1（計測カウンタ）・2（毎フレーム生成の削減）を試作して main と 10 回ずつ比較したが、フレーム時間・GPU 時間とも中央値で 0〜5% の差で、ばらつきの範囲内だった（§5.9）。
- 残る候補 3（形状データの集約）・4（draw 統合）は、削れるのは CPU 側の draw / bind 呼び出し（約 1,200 回）に限られ、描画順序（ブレンド順）の保持や形状バッファの寿命管理（§7）で複雑さが増す。現状の負荷では見合わない。
- Phase 4（GPU-driven rendering）は、さらに大きな再設計になる一方、測定上のボトルネックがない。

再検討する条件: 数万〜数十万規模の draw が必要になる、または CPU 側の描画記録時間がフレーム時間の支配項になった場合。その際は §4 の指標と、試作したカウンタ（§5.5）、シナリオ（§5.8）を再作成して判断する。

試作した実装（カウンタ・毎フレーム生成削減・`many_models` シナリオ）は、ブランチ `perf/gpu-renderer-step1` に残している（main には入れない）。

以下は調査の記録。§5.5 以降の「実装済み」は上記ブランチでの試作を指す。
## 1. 現行レンダリングアーキテクチャの概要

### 1.1 前提の訂正

Issue の「Glyph / Path / Style / Transform / clip」という分類は旧構成の想定。
Legacy 描画は #144 で廃止済みで、描画は Windfoil（`font_rasterizer/src/shader/windfoil.wgsl`）のみ。
clip 用のデータや Style 用のデータは存在しない（色・変形はインスタンスに内包）。

### 1.2 フレームの流れ

`ui_support/src/render_state.rs` の `async_render`:

1. `rasterizer_pipeline.update_buffer` / `set_screen_lens`（Uniform 更新）
2. `World::render()` → `model_batches`（`ModelRenderBatch`、モデル順を保持）
3. `model_batches_to_buffers` で `Buffers { glyph_buffers, vector_buffers, opacity }` の列に変換
   （surface → content の順で 1 モデルにつき最大 2 batch）
4. `RasterizerPipeline::run_all_stage`
   1. `RasterizerRenderrer::prepare`：`OverlapBindGroup` の Uniform を `write_buffer`
   2. `render_many`：**Windfoil paths pass**（Rgba16Float の premultiplied 色テクスチャへ全 batch を 1 pass で描画）
   3. **Windfoil resolve pass**（straight alpha へ変換して `outline_texture` へ）
   4. **Background pass**（shader art / 背景画像 / 単色クリア）
   5. **Composite pass**（`outline_texture` を screen へ合成）
5. `submit`

つまり 1 フレーム 5 render pass（background は shader art 等の有無で中身が変わる）。
`GpuTimer`（timestamp query）が pass ごとの GPU 時間を `GpuPass::{WindfoilPaths, WindfoilResolve, Background, Composite}` で計測できる。

### 1.3 GPU リソース一覧

| 種別 | 内容 | 生成・更新 | 場所 |
|---|---|---|---|
| グリフ形状 | char × Direction ごとに **BindGroup 1 個**（Storage: curves、Storage: rows、Uniform: header の **Buffer 3 個**） | グリフ登録時に `upload_buffer`（create_buffer + write_buffer）。更新なし・解放は `restore_device` による全作り直しのみ | `windfoil.rs::upload`、`vector_vertex_buffer.rs` |
| SVG 形状 | `VectorVertexBuffer<String>` で同じ構造（キーが文字列） | 同上 | `vector_vertex_buffer.rs` |
| インスタンス | `VectorInstances<T>` ごとに VERTEX Buffer 1 個（`InstanceRaw` = 96 byte/instance）。`GlyphInstances` は char ごとに 1 個、SVG はキーごとに 1 個 | 変更があれば `update_buffer` で全インスタンスを `Vec` へ再構築 → `write_buffer`。容量は 256 インスタンス単位で増加のみ（縮小しない）、増加時は Buffer を作り直す | `vector_instances.rs` |
| Uniform | `OverlapBindGroup`（view_proj、時刻、AA、レンズ等） 1 個 | 毎フレーム `write_buffer` | `overlap_bind_group.rs` |
| 不透明度 | batch ごとの f32。全て 1.0 なら固定の stride 0 Buffer を共有、1.0 以外があれば**毎フレーム Buffer を作成** | `render_many` | `windfoil_renderrer.rs` |
| 色テクスチャ | Rgba16Float 1 枚、resolve 用 BindGroup 1 個 | 生成時のみ | `windfoil_renderrer.rs` |
| screen / shader art / 背景画像 BindGroup | **毎フレーム `to_bind_group(device, ...)` で作成** | `screen_stage` ほか | `rasterizer_pipeline.rs` |

### 1.4 Pipeline / BindGroup

- paths pass の Pipeline は 1 つ（`fs_windfoil_even_odd` か `fs_windfoil_non_zero` を生成時に選択）。**paths pass 内の Pipeline 切り替えは 0 回**
- 全体の Pipeline：paths、resolve、screen、background image、shader art（任意）
- BindGroup 0：Uniforms（pass 中 1 回 set）。BindGroup 1：グリフごとの形状（**draw ごとに set**）
- Vertex Buffer 0：インスタンス（draw ごとに set）、Vertex Buffer 1：不透明度（batch が変わった時だけ set）
- 頂点バッファ・インデックスバッファは使わない。`vertex_index` から 6 頂点の外接矩形と、変形格子（12×12×6 頂点）を生成する

### 1.5 Draw Call の生成

`render_many` は batch → `VectorInstances`（SVG / グリフ）の順に走査し、**(形状, インスタンス Buffer) の組ごとに draw を 1 回**（`may_warp` の場合は変形メッシュ用にもう 1 回）発行する。

```
draw 数 ≒ Σ_batch (batch 内のユニークなグリフ種 + ユニークな SVG 種) (+ warp 分)
```

同じ文字でも batch が違えば別 draw になる（batch 間をまたいだ統合はしていない）。
インスタンス自体は `draw(0..6, 0..count)` でインスタンス化されており、同一グリフのまとめ描きは既に実現している。

### 1.6 描画順序・合成の制約

- 透明合成は premultiplied alpha の `BlendState`、深度バッファなし。**描画順がそのまま前後関係**
- 順序は「batch 順 → batch 内では SVG（`vector_buffers`）→ グリフ（`glyph_buffers`）→ それぞれ `VectorInstances` / `GlyphInstances` の並び順 → 同一 Buffer 内は `InstanceKey` 順（BTreeMap）」。つまり**同じ batch 内ではグリフ種ごとにまとまった順序**で描かれ、グリフ同士が重なる箇所の前後はグリフ種の並び順で決まる。これが「まとめ上げ後も維持すべき順序」の基準になる
- 不透明度は batch 単位（`Buffers::opacity`）。batch をまたいだ並べ替えは不可

### 1.7 ライフタイムと同期

- 形状 BindGroup はグリフ登録後に不変。デバイス喪失時は `restore_device` で全再登録
- インスタンス Buffer は `queue.write_buffer` で更新。wgpu が内部で staging を管理するため、GPU 実行中の上書き防止は自前で行っていない（行う必要がない）
- `max_storage_buffer_binding_size` / `max_buffer_size` を超える形状は `PathBufferTooLarge` エラー

## 2. 観点別の評価（Issue §10 の 1〜4）

### 2.1 NoGraphicsAPI の思想を取り込む価値が高い箇所

| 候補 | 現状の課題 | 期待効果 |
|---|---|---|
| **A. 形状データの集約**（全グリフの curves / rows / header を 3 本の大きな Storage Buffer へ、グリフ種ごとに offset を持つ） | グリフ 1 種ごとに Buffer 3 個 + BindGroup 1 個。CJK で数千種に達しうる。登録時の create_buffer + write_buffer も数千回 | Buffer / BindGroup 数の大幅削減、登録コスト削減、メモリの断片化減少。BindGroup 1 の set が不要になる（BindGroup を 1 回の set で固定可能） |
| **B. 形状オフセットをインスタンスに持たせる**（A の前提。`InstanceRaw` に `glyph_index` を追加し、シェーダーが `path_headers[glyph_index]` を引く） | 形状切り替えのたびに BindGroup を差し替えている | 異なる形状を 1 draw に混在可能になる（C の前提） |
| **C. インスタンス Buffer の集約と draw のまとめ上げ**（B の後） | グリフ種ごとに draw ＋ set_vertex_buffer ＋ set_bind_group | draw 数を「batch 数」程度まで削減できる。ただし順序の制約（§2.3）に注意 |

### 2.2 すでに同等の設計が実現されている箇所

- **インスタンシング**：同一グリフは `draw(0..6, 0..count)` で一括描画
- **頂点バッファ不使用の Vertex Pulling**：形状は Storage Buffer から `vertex_index` ベースで読み、外接矩形・変形メッシュはシェーダー内で生成
- **Pipeline の単一化**：paths pass の Pipeline は 1 つで、切り替えなし
- **Uniform の共通化**：`OverlapBindGroup` を全 draw で 1 回 set
- **不透明度の stride 0 共有**：不透明時は 1 個の Buffer を共有
- **pass の統合**：全 batch を 1 pass・resolve 1 回（`doc/llm-wiki/concepts/text-rendering-pipeline.md`）

### 2.3 変更すると逆に複雑化・性能悪化する可能性がある箇所

- **描画順序を無視した Pipeline / 形状ソート**：premultiplied alpha＋深度なしのため、重なる要素の見た目が変わる。統合は「連続する互換な draw」に限る
- **batch をまたぐ統合**：不透明度が batch 単位。統合するなら不透明度をインスタンス属性へ移す必要があり、`InstanceRaw`（現状 96 byte）が増える
- **形状 Buffer の動的アロケータ**：形状は登録のみで解放しない。まず append-only のリニアアロケータで足りる。自由リスト型は不要（解放を導入する場合のみ検討）
- **インスタンス Buffer の完全集約**：現状 `update_buffer` は「変更のあった `VectorInstances` だけ」書き込む増分更新になっている。1 本に集約すると、1 文字の変更でも広範囲の再書き込みになりうる。更新頻度が高い（スクロール・アニメーション）ため、**増分更新の利点を失うと CPU→GPU 転送量が悪化する可能性がある**
- **形状 header の Uniform → Storage 化**：Uniform は容量・アラインメント（256 byte の dynamic offset 制約）に制約があり、集約するなら Storage にする必要がある。バックエンドによる読み出し性能差は要測定
- **GPU-driven（Phase 4）**：draw 数が数百〜数千程度なら CPU 側コストは小さく、Indirect の効果は限定的な可能性が高い。Multi-draw indirect は wgpu で Feature 依存（ネイティブのみ）で、Web（wasm32）では使えない
- **WebGPU の制約**：`max_storage_buffers_per_shader_stage`（既定 8）、`max_storage_buffer_binding_size`（既定 128 MiB）が上限。A はこの制約内に収まる必要がある（現状の曲線 24 byte/本 × 数千グリフ ≒ 数 MB〜数十 MB のオーダーで収まる見込みだが、CJK フルロードでの実測が必要）

### 2.4 最小限の変更で効果を検証できる実装候補

優先順（低リスク → 高リスク）:

1. **計測の整備**（必須）：draw 数、`set_bind_group` 回数、`set_vertex_buffer` 回数、形状 Buffer 数・総バイト数、`write_buffer` 回数・バイト数、CPU の `render_many` 時間を `render_many` / `update_buffer` / `upload` にカウンタとして追加（debug ビルド or `DEBUG_FLAGS` 経由）。既存の `GpuTimer` と `kashikishi test` の統計出力（`scenario_test.rs`）へ接続する
2. **per-frame 作成の削減**：screen / shader art / 背景画像の BindGroup と、不透明度 Buffer の毎フレーム生成を、生成時または変更時のみに変更する（出力は変わらず、リスクが最も低い）
3. **形状データの集約プロトタイプ（A + B）**：`windfoil.rs::upload` を「共有 Storage Buffer へ append して offset を返す」方式に変更し、シェーダーは header/rows の offset をインスタンス経由で参照。draw はまだグリフ種ごとのまま（`first_instance` 等で `glyph_index` を渡す）にして、まず「Buffer 数・登録コスト・BindGroup 切り替え」だけを変化させる。見た目の変化が出ない
4. **連続する互換 draw のまとめ上げ**（3 の後）：同一 batch 内で 1 本のインスタンス Buffer に詰め直し、draw を 1 回にする。順序を保つため、グリフ種の順＝現行の draw 順と同じ並びで詰める。
5. Phase 4（GPU-driven）は 1〜4 の測定後に判断

## 3. 改修対象モジュールと依存関係

```
ui_support (render_state.rs, text_instances.rs, ui/*) ─ InstanceAttributes を生成
        │
        ▼
font_rasterizer
  vector_instances.rs  (InstanceRaw / VectorInstances)   ← B, C
  glyph_instances.rs
  glyph_vertex_buffer.rs / vector_vertex_buffer.rs        ← A（BindGroup 保持 → offset 保持へ）
  windfoil.rs          (Header / bands / upload / layout) ← A
  windfoil_renderrer.rs (render_many)                     ← C、計測
  rasterizer_pipeline.rs (per-frame BindGroup)            ← 候補 2
  shader/windfoil.wgsl (@group(1) の bind、vs_windfoil)    ← A, B
  gpu_timer.rs, overlap_bind_group.rs                     ← 計測
kashikishi/src/scenario_test.rs, ui_support/src/headless.rs ← 計測出力
```

- `windfoil.rs` の `layout()` と `windfoil.wgsl` の `@group(1)` 宣言、`InstanceRaw::desc()` と `InstancesInput` の `@location` は **Rust と WGSL で手動同期**している（`QUAD_VERTICES` / `WARP_GRID` も同様）。Phase 2 では共有型の管理方針（コメント＋テスト、または `naga` による検証）を決める必要がある
- `GlyphVertexBuffer::restore_device`（デバイス喪失時の再登録）も A の影響を受ける

## 4. 改修前に取得すべき性能指標

| 指標 | 取得方法 | 現状 |
|---|---|---|
| GPU 時間（pass 別） | `GpuTimer` / `kashikishi test` の `gpu_*_ms`（`scenario_test.rs`） | 取得可 |
| CPU フレーム時間 | `record_start_of_phase`（render 1〜5）、`avg_ms` / `max_ms` | 取得可 |
| draw 数 / BindGroup set 数 / VertexBuffer set 数 | `render_many` にカウンタ追加 | **未整備**（候補 1） |
| 形状 Buffer 数・BindGroup 数・総バイト数 | `windfoil::upload` にカウンタ追加 | **未整備** |
| `write_buffer` 回数・バイト数（フレームあたり） | `update_buffer` にカウンタ追加 | **未整備** |
| グリフ登録時間（初回描画） | `append_chars` の時間 | 一部ログあり（`e2e-performance.md`） |

テストケース（実利用を反映）:

1. 文字数の多い文書（ASCII 中心 / 日本語中心の 2 種）の静止表示
2. 頻繁な編集（連続入力・削除、削除アニメーション）
3. スクロール・カメラ移動（全インスタンスの更新が走る）
4. 複数モデル・モーダル（command palette、tagbase）— batch 数が多いケース
5. 複雑なベクター図形（SVG）と変形系モーション（`may_warp`）が多いケース

`kashikishi/e2e/scenarios/*.jsonl` の既存シナリオと `kashikishi test` のヘッドレス実行（`mise r e2e`）を土台にでき、スナップショットが既に**描画品質の回帰確認**になる。
計測は debug ではなく release ビルドで行う（`doc/llm-wiki/decisions/e2e-performance.md` の DX12 シェーダーコンパイル待ちに注意）。

## 5. 推奨する移行順序

1. 計測カウンタとベースラインの取得（候補 1）→ 結果を `doc/llm-wiki/decisions/` に記録
2. per-frame 作成の削減（候補 2）：単独で採否判断できる
3. 形状データ集約（候補 3, A + B）：Buffer 数・登録コスト・メモリの前後比較
4. 連続 draw のまとめ上げ（候補 4）：draw 数・CPU 時間の前後比較。インスタンス更新コスト（`write_buffer` バイト数）が悪化するなら不採用
5. GPU-driven（Phase 4）は 1〜4 の結果に基づき別途判断

各ステップで `mise r e2e`（スナップショット一致）、`mise r check`、`cargo test --all` を通す。

## 5.5 計測カウンタ（候補 1、実装済み）

`font_rasterizer::render_stats`（draw 数、draw したインスタンス数、BindGroup / VertexBuffer の set 回数、`write_buffer` の回数とバイト数、新規 Buffer 数とバイト数）を追加し、`kashikishi test` の performance.log に直前 30 フレームの平均として出力する。
計測コマンド: `cargo test -p kashikishi --test e2e_scenarios -- --ignored --nocapture`（release ビルド推奨）。

ベースライン例（debug、caret_lens シナリオ）: `draws=42 draw_instances=64 set_bind_groups=43 set_vertex_buffers=43 write_buffers=2 write_bytes=384`。
少量の文字ではインスタンス数に近い draw 数になっており、グリフ種ごとの draw が支配的であることが確認できる。大きな文書での測定は今後のベースライン取得で行う。

## 5.6 毎フレーム作成の削減（候補 2、実装済み）

- composite 用（`outline_texture`）、背景画像、シェーダーアートの BindGroup と Sampler を、毎フレーム作成から生成時（背景画像は設定時）に一度だけ作る方式へ変更した。`screen_stage` / `screen_background_image_stage` の不要になった `device` 引数は削除
- batch ごとの不透明度 Buffer は、不透明度の並びが前フレームと同じ間は使い回す（`RasterizerRenderrer::opacity_cache`）
- 出力は変わらない（`mise r e2e` のスナップショット一致、`mise r check`、`cargo test --all` 通過）。半透明モーダルがあるシナリオでは `buffers_created` の削減で効果を確認できる

## 5.7 測定結果（release、e2e シナリオ 28 スナップショット、改修前 HEAD と現在の比較）

- フレーム時間（CPU＋読み戻し）の平均: 5.18 ms → 4.54 ms、GPU 時間の平均: 0.870 ms → 0.831 ms。ただし 1 スナップショットあたり 30 フレームの平均でマシン負荷による揺れが大きく（同一シナリオ内でも ±2 ms）、候補 2 単独の効果としては**有意とは言えない**
- 定常状態の `buffers_created` は全シナリオで 0（候補 2 の不透明度 Buffer の使い回しが効いている）
- 小さなシーンでは `draws ≒ draw_instances`（例: windfoil_test 76 draws / 117 instances、tagbase_memo 40 / 51）で、グリフ種ごとの draw が支配的。command_palette は 146 draws / 927 instances
- 毎フレームの `write_bytes` は 384〜1248 byte（Uniform のみ）で、インスタンス Buffer の更新は定常状態では発生しない。スクロールや入力のフレームでのみ増える（例: tagbase_memo 09 で 6336 byte）
- 大きな文書（CJK 数千字）での測定は、該当シナリオがないため未実施。候補 3 の前に専用シナリオを追加する

## 6. レビュー結果

1. 計測カウンタの追加を先行して着手する：**OK**
2. 形状集約の寿命管理：§7 で認識合わせ
3. 不透明度のインスタンス属性化による `InstanceRaw` のサイズ増：**許容**

## 7. 形状バッファの寿命と再構築（フォント切り替え）

`RenderState::refresh_font_buffers`（`render_state.rs`）は、フォント切り替え時に `GlyphVertexBuffer` を**丸ごと新規作成**し、`registerd_chars` を全て再登録する。旧 `GlyphVertexBuffer` は Drop で解放される。
デバイス喪失時の `restore_device` も同様に全再登録。したがって「append-only」が成り立つのは**同一 `GlyphVertexBuffer` の生存期間内**のみで、再構築は既に存在する。

方針:

- 集約 Buffer（アリーナ）は `GlyphVertexBuffer` / `VectorVertexBuffer` が**個別に所有**する（グローバルにしない）。フォント切り替え時は現行どおり新しい `GlyphVertexBuffer` を作り、アリーナごと入れ替える。旧アリーナは Drop で解放されるので、フリーリスト型のアロケータや断片化対策は不要
- SVG の `VectorVertexBuffer<String>` はフォントと独立しており、フォント切り替えの影響を受けない（別アリーナ。`restore_device` 時のみ再構築）
- 容量不足時は倍々に拡張し、既存内容を `copy_buffer_to_buffer` でコピーする（offset は不変なので登録済みの index は無効にならない）。上限は `max_storage_buffer_binding_size`（超過時は現行どおり `PathBufferTooLarge`）
- **注意**: 形状 index を `InstanceRaw` に焼き込むと、フォント切り替え・デバイス復旧の再構築でインスタンス側の値が古くなる。そのため index は焼き込まず、draw 時に `(char, Direction)` → index を解決して渡す（例：draw ごとの `first_instance` や小さな per-draw 引数）。候補 3 ではこの方式にとどめ、焼き込み（候補 4 のまとめ上げ）は再構築時にインスタンスを再書き込みする仕組みとあわせて再検討する
- 見た目・挙動：現行も切り替え時に同期的に全再登録しているため変わらない。Buffer 数減により登録コストはむしろ改善が見込める

### 5.8 大量モデル・大量文字ケースの測定

シナリオ `kashikishi/e2e/scenarios/many_models.jsonl` を追加した（50 モデル × ランダム 200 文字 = 約 10,000 文字）。文字は日本語フォントに確実にグリフがある範囲（JIS 第一・第二水準漢字、ひらがな、カタカナ、英数字の約 6,500 種）から決定論的に生成している。release ビルドでの結果（30 フレーム平均）。

| snapshot | avg_ms | gpu_ms | draws | draw_instances | set_bind_groups | set_vertex_buffers | write_bytes | buffers_created |
|---|---|---|---|---|---|---|---|---|
| 01_many_models | 12.4 | 2.30 | 1194 | 1206 | 1195 | 1195 | 384 | 0 |
| 02_zoomed | 14.4 | 1.38 | 1194 | 1206 | 1195 | 1195 | 384 | 0 |
| 03_circle | 11.7 | 1.53 | 1194 | 1206 | 1195 | 1195 | 384 | 0 |

- 小規模シーンに比べ draw 数が約 10〜15 倍（1194）になり、フレーム時間は 12 ms 前後（約 80 fps）。定常時の書き込み・リソース生成は 0 に近い。
- draw ≒ 異なる字形の数で、同一字形の再利用がほぼ無い（ランダム文字のため最悪ケース寄り）。候補 3/4（形状集約・draw 統合）の基準値とする。
- 初版はグリフの無い字（中国語の漢字等）を含み、描画されない字で draw 数が過小だった。第二水準までに制限して修正した。
- 未解明: 10,000 文字に対し draw_instances が約 1,200 に留まる。可視範囲外のモデル/文字が描画対象から外れている可能性があり、要確認。
### 5.9 main とブランチの 10 回比較（`many_models`、release）

各 10 回、30 フレーム平均の平均 / 中央値（ms）。

| snapshot | main フレーム | ブランチ フレーム | main GPU | ブランチ GPU |
|---|---|---|---|---|
| 01_many_models | 6.34 / 5.79 | 5.56 / 5.52 | 2.51 / 2.12 | 1.99 / 1.96 |
| 02_zoomed | 4.79 / 4.62 | 4.51 / 4.56 | 1.15 / 1.07 | 1.07 / 1.08 |
| 03_circle | 5.14 / 4.90 | 5.08 / 4.81 | 1.41 / 1.29 | 1.51 / 1.28 |

- 3 回測定では 15〜35% の改善に見えたが、10 回では中央値で 0〜5% で、ばらつきの範囲内だった。
- `avg_ms − gpu_ms`（CPU 側＋待ち時間の粗い見積もり）の減少は 5〜7% 程度。CPU 時間の単独計測は行っていない。