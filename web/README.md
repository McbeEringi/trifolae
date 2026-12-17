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

## 公開

`6ca.me` を管理する Cloudflare アカウントを使う。`npm run deploy` は Wasm をビルドしてからデプロイする。

```sh
npm run deploy -- --dry-run
npx cf auth login
npm run deploy
```
