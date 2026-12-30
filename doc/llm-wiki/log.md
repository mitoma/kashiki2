# Log
## [2026-12-29] feat | COLR カラー絵文字を Windfoil のレイヤー描画で表示

- `color_glyph.rs` で COLRv0 / COLRv1 のペイントを「変換済み輪郭 + 単色」のレイヤー列へ平坦化する。グラデーションはストップ色の平均で近似し、SrcOver 以外の合成モードの中身は描かない
- `WindfoilHeader` にレイヤー色を持たせ、色付きレイヤーはインスタンス色の代わりに使う (不透明度は掛け合わせる)。被覆率の積分は変更なし。描画はレイヤー数だけ draw を重ねる
- カラーグリフは送り幅が 1em に収まるよう縮小する (Noto Color Emoji は送り幅 1.245em)
- `fonts/NotoColorEmoji-COLRv1.ttf` を同梱し、`FontRepository` の絵文字フォント枠で白黒 / カラーを切り替える (`system:change-emoji-font-ui`、設定 `color_emoji`)
- グリフキャッシュの形式をレイヤー列に変更し `CACHE_VERSION` を 3 にした
## [2026-11-28] perf | Windfoil の非線形変形を変形格子メッシュで描画

- 距離依存モーションのグリフを外接矩形 1 枚ではなく 12×12 の変形格子メッシュ (TriangleList) で描き、fragment の Newton 法を補間済み局所座標から 2 回だけ行う
- 変形量の継続法と外接矩形計算 (`warped_bounds` / `bulged_bounds`) を削除。折り返し部分は塗らずに捨てる代わりに重なった層を両方描く
- `windfoil_test` の GPU paths パス: 01_start 1.32 → 0.72 ms、02_zoomed 0.92 → 0.40 ms
## [2026-11-28] feat | headless 実行で GPU パスごとの時間を記録

- `TIMESTAMP_QUERY` が使える場合、`gpu_timer::GpuTimer` で paths / resolve / background / composite の各パスの GPU 時間を測り、`performance.log` に `gpu_*_ms` として残す
## [2026-11-28] perf | Windfoil の変形グリフ矩形がズーム時に画面全体へ広がる問題を修正

- `warped_bounds` の余白を「最長の格子辺の半分を全体に加える」から「連続 3 格子点の弦からのずれをその 3 点の周りにだけ加える」に変更
- psychedelic でズームした状態では約 30 個の変形グリフが全画面の矩形になり、全画素で Newton 法と積分が走っていた (49 ms → 2〜3 ms/frame)
- headless 実行でスナップショット直前 30 フレームの実時間を `performance.log` に記録する。比較対象にはしない
- 演出用の乱数を `font_rasterizer::random::rng` に集約し、headless 実行では固定シードにした。psychedelic を使う `windfoil_test` シナリオもスナップショット比較できる
## [2026-11-28] perf | Windfoil の距離依存変形を fragment 逆写像に置換

- compute の曲線事前投影 (`project_curves` / `projected_curves.rs`) と全曲線を走査する `projected_integral` を削除
- fragment で Newton 法 (変形量の継続法つき) によりピクセルを変形前の局所座標へ戻し、通常のバンド積分を再利用
- 真横に近い視点ではピクセル四隅の逆射影の外接矩形を積分範囲にし、極細グリフの塗り漏れを防ぐ
- naga の HLSL 出力で構造体内 `mat2x2` が壊れるため、ヤコビ行列は列ベクトル 2 つで保持する

## [2026-11-07] fix | Card surface inset を border SVG に一致

- `border_top_left.svg` の 9-unit viewBox から inner corner radius 4/9、border edge inset 17/18 を導出
- Card surface geometry を border 内側の二次曲線に一致させ、tagbase の E2E golden を更新


## [2026-11-06] fix | Card fill を角丸 border に一致

- 0.5 セル outset の四角い fill を、bound と固定半径から生成する rounded SVG surface に変更
- 横書き/縦書き meta card の E2E 画像で角丸内側の塗りを確認し、golden 更新後に通常比較で全シナリオ成功

## [2026-11-06] fix | Card surface を border 内縁まで拡張

- TextEdit surface に per-side outset を追加し、Card で border 有効時だけ各辺 0.5 セルを設定
- 水平/垂直 E2E 画像で Rounded border 内側の塗りを確認し、golden 更新後に通常比較で全シナリオ成功

## [2026-11-06] fix | Card overlay surface の座標系を修正

- ModalWorld overlay に surface instances の経路を追加し、Tagbase meta card の面を RenderData batch に渡す
- TextEdit surface に glyph と同じ camera detail を設定し、`IGNORE_CAMERA` overlay での投影ずれを解消
- tagbase E2E golden を更新し、通常比較で全シナリオ成功

## [2026-11-05] refactor | Windfoil model batch を一括 resolve

- Windfoil に順序付き複数 Buffers の draw collection を追加し、normal/modal ごとの render pass と resolve を一回に集約
- Legacy は coverage/count のモデル間混在を避けるため per-batch composite fallback を維持
- command palette phase avg 約 20→1 ms、tagbase 約 6→<1 ms (debug、GPU timestamp ではない)
- E2E の微小な AA/量子化差を確認して PNG golden を更新し、通常比較で全シナリオ成功

## [2026-11-05] ingest | Model bound surface と E2E 描画検証を反映

- bound 面のモデル順合成、TextEdit の既定テーマ面、Legacy / Windfoil 共通合成段を設計・実装
- `model-bound-surface` decision と `model-surface-e2e` workflow、実装 source summary を追加
- `text-rendering-pipeline` と `index.md` を更新。tagbase memo の swap 中 snapshot を追加
- E2E golden を更新後、通常比較で全シナリオ成功。残課題は角丸・半透明・border 境界共有

## [2026-09-13] ingest | テキストラスタライズ品質改善を反映

- `font_rasterizer` の現行 WGSL を再確認し、signed coverage の格納 (`count.r/g/b`) と outline resolve の説明を更新
- `VectorVertexBuilder` のサブパス中心点探索と、`StraightenOutlineBuilder` / `straight_run_simplifier` によるほぼ直線の簡約を component / source / pipeline に反映
- debug 専用の MAX coverage 試行は historical な知見として扱い、現行 production の平均化ロジックと区別
- 残課題は conservative rasterization の条件差に対する signed coverage の品質評価と overlap remover の将来位置づけ

## [2026-08-14] ingest | Arborium への構文解析基盤移行を反映

- `Cargo.toml`、`highlighter/src/lib.rs`、`markdown_heading_splitter/src/lib.rs` を source として追加
- Arborium の language feature、Markdown inline / code fence の二段解析、見出し抽出経路を component に整理
- `index.md` に syntax analysis の component / source を追加

## [2026-07-19] bootstrap | 初期 schema と seed pages を作成

- `doc/llm-wiki/` を新設
- `README.md`, `schema.md`, `index.md`, `log.md` を追加
- 初期 seed として concepts / decisions / workflows / sources を追加
- Tier 1 と Tier 2 backlog を `index.md` に記録

## [2026-07-19] ingest | Tier 1 の source を反映

- `doc/memo/font.md` を source 化し、glyph モデルの component を追加
- `/memories/repo/text_buffer_design.md` を source 化し、layout / preedit の説明へ反映
- `/memories/repo/vector_vertex_aa_analysis.md` を historical source 化
- `/memories/repo/font_overlap_artifact_notes.md` を source 化し、AA strategy の保留論点を更新
- `index.md` の Tier 1 backlog を完了扱いに更新

## [2026-07-19] ingest | Tier 2 第一波のコード source を反映

- `font_rasterizer/src/rasterizer_pipeline.rs` を source 化し、rendering pipeline の実行段を明文化
- `text_buffer/src/layout.rs`, `editor.rs`, `action.rs` を source 化
- `editor-buffer-model` と `action-system` の概念ページを追加
- `index.md` の Tier 2 backlog を部分更新し、残件を vector vertex と shader 群に絞った

## [2026-07-19] ingest | Tier 2 第二波のコード source を反映

- `font_rasterizer/src/vector_vertex.rs` を source 化し、vector vertex builder component を追加
- `font_rasterizer/src/shader/overlap_shader.wgsl`, `outline_shader.wgsl` を source 化
- text rendering pipeline と anti-aliasing strategy を更新
- `index.md` の Tier 2 backlog を完了扱いに更新

## [2026-07-19] ingest | Tier 3 の構造拡張を反映

- shader art system の component / source を追加
- overlap remover の component / decision / source を追加
- `ModalWorld` と代表 world 実装を整理した world-scene-architecture concept と source を追加
- `index.md` の Tier 3 backlog を完了扱いに更新

## [2026-07-19] ingest | 外部 URL source の運用を追加

- raw を置かない URL source 取り込みのルールを `schema.md` と workflow に追加
- Evan Wallace の `Easy Scalable Text Rendering on the GPU` を source summary として追加
- text rendering pipeline に外部由来の基礎アルゴリズム参照を追加

## [2026-07-19] ingest | analytical anti-aliasing の外部記事を追加

- FrostKiwi の `AAA - Analytical Anti-Aliasing` を raw なし URL source として追加
- anti-aliasing strategy と既存 AA source summary を更新

## [2026-11-01] query | E2E 高速化の調査

- debug / release / `WGPU_DEBUG=1` の各構成で `tagbase_memo` シナリオの実行時間を計測
- release が遅いのは、DX12 FXC が最適化ありで windfoil シェーダーをコンパイルするためと特定
- `decisions/e2e-performance.md` を draft（保留）として追加し、`index.md` に追記
- 残課題: 対応する場合は release + `WGPU_DEBUG=1` を第一候補として再検討する

## [2026-12-30] feat | グリフ間モーフィング

- `font_rasterizer` の windfoil.wgsl / windfoil.rs / morph.rs を読み、GPU 上のグリフ間モーフィングを追加
- CPU で対応付ける比較方式を `GlyphInstances::new_morph_cpu` として追加。連鎖の始点を近似弧長上で位置合わせし、両側の曲線境界の和集合で同数の 1:1 対応列を作る
- CPU 対応済み連鎖は通常の `chain()` を再適用せず binding 3 に登録し、文字ペア・描画方向ごとに bind group をキャッシュする
- `font_rasterizer_example` で GPU / CPU の同じ文字ペアを交互に表示できるようにし、headless WebGPU で CPU 方式の `t=1` と通常描画のピクセル一致を確認
- `concepts/text-rendering-pipeline.md` にモーフ経路 (連鎖化・index の対応付け・別 pipeline) を追記
- 残課題: GPU での見た目と性能の確認、ui_support / kashikishi への組み込み

## ルール

- 見出しは `## [YYYY-MM-DD] kind | title` 形式にする
- `kind` は `ingest`, `query`, `lint`, `bootstrap`, `refactor` を想定する
- 1 エントリには「何を読んだか」「どのページを更新したか」「残課題は何か」を短く残す