---
title: Source Summary - Rasterizer Pipeline
kind: source
status: production
updated: 2026-09-13
source_refs:
  - ../../font_rasterizer/src/rasterizer_pipeline.rs
related_pages:
  - ../concepts/text-rendering-pipeline.md
---

# Source Summary - Rasterizer Pipeline

## 対象 source

- `font_rasterizer/src/rasterizer_pipeline.rs`

## 要約

- `RasterizerPipeline` は文字とベクトル図形を GPU でラスタライズし、screen へ合成する最上位パイプラインである
- 構成は大きく `RasterizerRenderrer` による outline 生成、screen pass、background image pass、shader art pass に分かれる
- `Quarity` は oversampling 比率と固定解像度、上限制約付き very high を含む品質設定である
- modal 用に別の `RasterizerRenderrer` と outline texture を持ち、modal background の重ね描きに対応する
- `run_all_stage` は prepare / render / background / screen の順で各段を実行する
- `set_shader_art` と `update_buffer` は screen 側の背景表現と時間依存 uniform 更新を担う
- `set_screen_lens` は Windfoil の `Uniforms`（`windfoil.wgsl` の `u_lens_*`）にレンズを設定する。フラグメントはピクセルをレンズ越しの位置へ写してからアウトラインを評価するので、拡大しても輪郭がぼやけず、背景画像やシェーダーアートには掛からない。頂点側は外接四角形をレンズで広がる範囲まで拡げ、変形格子の頂点はレンズの逆写像で動かす。レンズの形は円（`ScreenLensShape::Circle`）と、書き進む方向に伸びる角の丸い帯（`ScreenLensShape::Band`、超楕円の等高線で拡大率が決まる）がある。どちらも距離がずれに比例するので、逆写像は 1 次元の二分法で解ける。`ui_support::caret_lens` がフォーカス中のキャレット（イージング途中の現在位置）を投影した位置、またはマウスポインタの位置（`RenderState` が `PointerMoved` / `PointerLeft` から保持し、ヘッドレスでは `action_recorder:pointer` で指定）を毎フレーム渡す。設定 `caret_lens`（`Off` / `Circle` = 円形ルーペ / `Line` = 行ルーペ / `Mouse` = マウスルーペ、旧 bool 設定は true→Circle として読む）を `system:change-caret-lens-ui` / `system:change-caret-lens`（引数 off / circle / line / mouse）で切り替える。マウスルーペの大きさは画面上のキャレットの長さ（文字の大きさ）に合わせる
- glyph の outline は `font_converter.rs` で `StraightenOutlineBuilder` を通し、ほぼ直線の曲線ランを簡約してから `VectorVertexBuilder` へ渡す

## wiki への影響

- text rendering pipeline 概念の「どのステージがどこで走るか」を補強する
- shader art を Tier 3 の独立トピックとして切り出す起点になる