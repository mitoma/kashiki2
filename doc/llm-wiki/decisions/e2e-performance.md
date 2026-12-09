---
title: E2E Performance
kind: decision
status: draft
updated: 2026-12-10
source_refs:
  - ../../../mise.toml
  - ../../../kashikishi/tests/e2e_scenarios.rs
  - ../../../kashikishi/src/scenario_test.rs
  - ../../../ui_support/src/headless.rs
  - ../../../ui_support/src/render_state.rs
related_pages:
  - ../concepts/world-scene-architecture.md
  - ../components/shader-art-system.md
---

# E2E Performance

## 決定

E2E（`mise r e2e`）の高速化は、現時点では見送る（保留）。
デバッグビルドで 1 シナリオあたり約 20 秒かかるが、無理に対応するほどではないと判断した。
以下は再検討するときのための調査メモである。

## 前提: ヘッドレス実行の時計

- `kashikishi test` のヘッドレス実行は `ClockMode::Fixed` で動き、1 フレームごとに `--frame-ms`（既定 16ms）だけ内部時計を進める
- 演出用の乱数 (`font_rasterizer::random::rng`) もヘッドレス実行では固定シードになり、psychedelic を含むシナリオも決定的に再生される- シナリオの `wait` は内部時計の差で判定するので、実時間では待っていない
- そのため「wait の間だけ時計を進める」案は、すでに実現されている

## 計測結果

`tagbase_memo` シナリオ（1101 フレーム、スナップショット 12 枚）を、`kashikishi.exe test` を直接起動して計測した。

| 構成 | 時間 | 備考 |
|---|---|---|
| debug（`--frame-ms` 16 / 100 / 500） | 17.4 / 12.6 / 10.1 秒 | フレーム数を減らしても約 10 秒は残る |
| debug、起動のみ（`--max-frames 1`） | 約 7.5〜7.9 秒 | |
| release | 約 28〜30 秒 | debug より遅い |
| release、起動のみ（`--max-frames 1`） | 約 22〜30 秒 | 2 回目も遅く、初回だけの遅れではない |
| release + `WGPU_DEBUG=1` | 約 10〜11 秒 | スナップショットはすべて期待値と一致 |

## release が遅い原因

- `RUST_LOG=trace` のログを見ると、起動時に DX12 で windfoil シェーダー（`vs_windfoil` / `fs_windfoil_non_zero`）を生成するところで、合計約 28 秒止まっていた
- wgpu の `InstanceFlags::from_build_config()` は、`debug_assertions` が有効なときに `DEBUG` フラグを立てる。DX12 の FXC はこのフラグがあると最適化を省く
- release ビルドでは最適化が有効になるため、FXC のコンパイルが極端に遅くなる
- フレーム処理そのものは release のほうが速い（release 約 3 秒、debug 約 10 秒）
- `render_state.rs` は `InstanceDescriptor::new_without_display_handle_from_env()` を使っているので、環境変数 `WGPU_DEBUG=1` で `DEBUG` フラグを立てられる
- DX12 を強制しているのはヘッドレス描画のときだけである。ウィンドウ表示での起動時間に影響があるかは確認していない

## 再検討するときの候補

1. release + `WGPU_DEBUG=1` で実行する（約 2 倍速くなる見込み）
   - `mise.toml` の `e2e` / `e2e-update` を `cargo test --release` に変える
   - `e2e_scenarios.rs` から子プロセスに `WGPU_DEBUG=1` を渡す。またはヘッドレス描画時にコード側で `InstanceFlags::DEBUG` を立てる
   - release ビルドの分、ビルド時間とディスク使用量が増える
2. DXC を使う（`WGPU_DX12_COMPILER=dxc`）。`dxcompiler.dll` を用意する必要があるため未検証
3. シナリオを並列に実行する
4. `[profile.dev.package."*"]` で依存ライブラリだけ最適化する。過去にビルドが遅くなるため見送った経緯がある（`Cargo.toml` のコメント）
5. スナップショットを撮るときだけ GPU から読み出す

## 注意

- `kashikishi.exe` は release では `windows_subsystem = "windows"` になるため、PowerShell から `& exe ...` で起動すると終了を待たずに戻る。計測では `Start-Process -Wait` を使う
- ログは標準出力ではなく `%LOCALAPPDATA%\kashikishi\logs\kashikishi.log` に出力される

## 2026-12-09: 通常のウィンドウ起動の調査

上記のヘッドレス調査とは別に、Windows / AMD Radeon(TM) Graphics / wgpu 30.0.2 で、
`cargo build --release -p kashikishi` のバイナリを直接起動して計測した。
設定・フォント名・グリフ・ドライバの既存キャッシュは削除していない。
一時的に `main`、`RenderState::new`、最初の `update` / `async_render` に
`Instant` とミリ秒精度のログを追加し、計測後に撤去した。
各プロセスは最初の present を確認してからウィンドウの終了要求で正常終了させた。

時間は **main の先頭から最初の `Queue::present` の呼び出しが戻るまで**。
ビルド・OS のプロセス起動前処理・画面への実際の走査完了・演出の完了は含まない。

| 環境変数 | 使用バックエンド | 時間 | 回数 |
|---|---|---|---|
| 指定なし | Vulkan | 708〜836ms | 6 |
| `WGPU_BACKEND=vulkan` | Vulkan | 325〜362ms | 3 |
| `WGPU_BACKEND=vulkan,dx12` | Vulkan | 635ms | 1 |
| `WGPU_BACKEND=dx12` | DX12 | 1744〜1746ms | 2 |
| `WGPU_BACKEND=dx12`, `WGPU_DEBUG=1` | DX12 | 1510〜1557ms | 2 |

### 主因は未使用バックエンドも含む初期化・アダプター列挙

`RenderState::new` は `InstanceDescriptor::new_without_display_handle_from_env()` を使う。
既定では全バックエンドが要求され、この環境では Vulkan・DX12・GL の Instance が生成された。
wgpu の `request_adapter` は有効なバックエンドすべてのアダプターを列挙してから選択するため、
最終的に Vulkan を使う場合でも DX12・GL の準備と列挙の時間がかかる。
詳細ログでも Vulkan、DX12（GPU と Microsoft Basic Render Driver）、GL の4候補を確認した。

| 処理 | 既定設定の詳細計測3回 | Vulkan のみに限定した詳細計測1回 |
|---|---|---|
| Instance 生成 | 158〜177ms | 49ms |
| アダプター選択（Surface 作成後） | 257〜286ms | 8ms |
| 選択後の Device 作成 | 30〜38ms | 32ms |

既定設定の詳細ログでは GL の Instance 生成だけで約102msかかっていた。
GL を除いた `vulkan,dx12` でもアダプター選択に約270msかかり、
Vulkan のみに限定すると約8msになる。
したがって、この環境では追加バックエンドの初期化・列挙を避けることが最優先の改善候補となる。
ただし Vulkan 固定を全環境に適用すると互換性を変えるため、実装時は GPU 選択方針や
失敗時のフォールバック、ユーザー指定の環境変数との整合性を別途検討する。

### その他の内訳と注意点

- 通常起動のフォント準備全体は約10〜13ms、フォント一覧は382ファイルすべてキャッシュに当たり約1〜2ms。
- Vulkan の初期パイプライン生成は約12〜19ms。最初の描画処理全体も約15〜18msで、
  そのうちグリフ登録が約5〜6ms、SVG登録が約7〜8ms。描画自体は主因ではない。
- 最初の present 前に `2862x1503` → `1000x750` の2回のリサイズが発生した。
  Surface の再設定などを含むリサイズ処理は計約60〜77ms、パイプライン再構築部分は各約6〜10ms。
  初期の `256x256` 用と合わせてパイプラインが3回生成されるため、二次的な改善候補。
- 現在の通常ウィンドウ起動では、以前のヘッドレス調査にあった約25秒のコンパイル待ちは再現しなかった。
  DX12 指定では初期パイプライン生成に約1.17〜1.18秒かかるが、
  これは既定の Vulkan 起動とは別のボトルネック。
- コールドキャッシュや他GPUでの値ではない。この環境で数秒以上の通常起動遅延は再現していない。
  対策コード・恒久的なバックエンド設定はこの調査では変更していない。

### 暫定対策: Windows のウィンドウ起動で Vulkan を先に試す

Windows の通常ウィンドウ起動では、`WGPU_BACKEND` が未指定のときだけ
Vulkan 単独の Instance を作ってアダプターを要求する。
Surface 作成またはアダプター取得に失敗した場合は警告を記録し、
従来どおりのバックエンド設定で Instance・Surface を作り直して再試行する。
Device 作成に失敗した場合はフォールバックせず、エラーとして報告する。

- 明示的な `WGPU_BACKEND` 指定は優先し、指定外のバックエンドにはフォールバックしない。
- Windows のヘッドレス描画は既存の DX12 強制を維持する。
- Windows 以外の初期化と、デバイス喪失からの復旧処理は変更しない。
- 暫定処理は `GpuDevice::request_initial` の Windows 専用ブロックに隔離した。
  wgpu 側で未使用バックエンドの初期化・列挙コストが改善されたら、このブロックを削除する。
  関連する [gfx-rs/wgpu#9932](https://github.com/gfx-rs/wgpu/issues/9932) と
  [gfx-rs/wgpu#10775](https://github.com/gfx-rs/wgpu/pull/10775) は DX12 の列挙対象を絞るもので、
  この暫定対策全体を不要にする修正ではない。

Windows / AMD Radeon(TM) Graphics の release バイナリで以下を確認した。
通常起動では Vulkan のみの初期化、`WGPU_BACKEND=dx12` では DX12 の使用、
存在しないドライバの JSON を `VK_DRIVER_FILES` / `VK_ICD_FILENAMES` に指定した場合は
警告後の DX12 へのフォールバックを確認し、いずれも描画コマンドが送信された。
Vulkan を明示指定した状態でドライバを無効にした場合は、指定外にフォールバックせず失敗した。
全テストと `mise r check`、GPU テスト（初期化時の列挙対象・描画・デバイス喪失からの復旧）も成功。
ヘッドレスは `WGPU_BACKEND=vulkan` を指定しても DX12 が使われることを確認した。
