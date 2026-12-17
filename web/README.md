# Trifolae Web

`trifolae.6ca.me/app/` にブラウザ版を配信する Cloudflare Workers プロジェクト。`public/` に置いたファイルを Workers Static Assets で配信する。仕様は [DESIGN.md](DESIGN.md) を参照。

`/` は [`public/_redirects`](public/_redirects) で `/app/` に一時リダイレクトする。トップページを用意するときはこのルールを削除し、`public/index.html` を追加する。

## ローカル開発

Node.js、Bun、Rust を用意する。プレビューには WebGPU 対応のブラウザが必要。

```sh
cd web
bun install --frozen-lockfile
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
npm run build
npm run dev
```

`http://127.0.0.1:8787/app/` を開く。開発サーバーは Miniflare を使う。Rust 側を変更したときは `npm run build` で Wasm を作り直す。

Rhai のシンタックスハイライトを有効にするには、`cm.6ca.me/index.mjs` で `@codemirror/language` の `StreamLanguage` を `EditorView`、`setup` と一緒に公開する。

Web 版のビューポートは wgpu で描画し、グリッドの数値には組み込み字形を使う。

### Rhai LSP

`cm.6ca.me/lsp-client.mjs` は `index.mjs` と同じビルドで生成し、CodeMirror のモジュールを共有する。

```js
export { LSPClient, languageServerExtensions } from "@codemirror/lsp-client";
```

`Compartment` は `index.mjs` から読み込む。

[Rhai LSP](https://github.com/rhaiscript/lsp) のサブモジュールを初期化し、リポジトリのルートで Wasm と Trifolae の定義ファイルを生成する。関数やメソッドの登録を変えたときも `build:lsp` で更新する。

```sh
git submodule update --init web/vendor/rhai-lsp
npm --prefix web run build:lsp
npm --prefix web run dev
```

別のチェックアウトを使う場合は `npm --prefix web run build:lsp -- /path/to/rhai-lsp` で指定する。

`/app/?lsp=1` を開くと、Web Worker が Wasm 版 Rhai LSP を実行する。エディタは補完を LSP に問い合わせる。Worker は Rhai のスコープに基づく補完に加え、Trifolae の仕様に基づくメソッド、マップのキー、引数の候補を返す。シーンの内容はブラウザ内で CodeMirror から Worker に渡る。公開版でも同じ方法で有効にできる。デプロイ前に `build:lsp` を実行して `public/app/lsp/` に配信用ファイルを生成する。

## 公開

`6ca.me` を管理する Cloudflare アカウントを使う。`npm run deploy` は Wasm をビルドしてからデプロイする。

```sh
npm run deploy -- --dry-run
npx cf auth login
npm run deploy
```
