# 炊紙（kashikishi）開発ガイド

炊紙は Rust と WebGPU(wgpu) で開発された三次元空間テキストエディタです。  
アーキテクチャの詳細は [`doc/project.md`](../doc/project.md) を参照してください。

## ドキュメント及びコミュニケーション

日本語を使用します。

## ビルド・テスト・Lint コマンド

| コマンド | 内容 |
|---|---|
| `mise r build` | 開発中のコンパイル確認 |
| `mise r check` | fmt + clippy + clippy-tests をまとめて実行 |
| `mise r test` | 全テスト実行 |
| `mise exec -- cargo test -p <crate名> <テスト関数名>` | 対象テストを実行 |
| `mise r debug-kashikishi` | デバッグビルドで炊紙を起動（`RUST_LOG=info`） |
| `mise r kashikishi` | リリースビルドで炊紙を起動 |

開発サイクルでは `mise r build` を基本に、必要な対象テストだけを実行してください。
各編集のたびに `mise r check` や全テストを繰り返さず、PR を作る前に `mise r check` を通してください。
`mise r check` はテストを実行しないため、変更の影響範囲に応じて `mise r test` や E2E を追加します。
ドキュメントだけの変更では、ビルドやテストを省略できます。
開発は主に **Windows** 上で行われるため、Bash ではなく **PowerShell** を使用してください。

## 機能開発フロー

機能開発を始める際は [`doc/ai-agent/workflows/agent-development.md`](../doc/ai-agent/workflows/agent-development.md) のフローに従ってください。  
タスクごとに worktree（またはブランチ）で作業し、エージェントがコミットして Pull Request で開発者に引き渡します。

## コーディング規約

- エラー型は `thiserror` で定義する
- wasm32 向けの分岐は `#[cfg(target_arch = "wasm32")]` で記述する
- 新しい操作を追加する際は `ActionProcessor` トレイトを実装し `ActionProcessorStore::add_processor` で登録する
- 新しい画面（シーン）を追加する際は `World` トレイトを実装し `ModalWorld` で切り替える

## コミットメッセージ規約

[`doc/commit-message.md`](doc/commit-message.md) を参照してください。