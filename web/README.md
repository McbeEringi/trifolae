# Trifolae Web

`trifolae.6ca.me/app/alpha/` に現行のブラウザ版を配信する Cloudflare Workers プロジェクト。`public/` に置いたファイルを Workers Static Assets で配信する。仕様は [DESIGN.md](DESIGN.md)、フロントエンドから使う公開インターフェースは [API.md](API.md) を参照。

`/`、`/app`、`/app/` は [`public/_redirects`](public/_redirects) で `/app/alpha/` に一時リダイレクトする。トップページを用意するときは `/` のルールを削除し、`public/index.html` を追加する。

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

`http://127.0.0.1:8787/app/alpha/` を開く。開発サーバーは Miniflare を使う。Rust 側を変更したときは `npm run build` で Wasm を作り直す。

Rhai のシンタックスハイライトを有効にするには、`cm.6ca.me/index.mjs` で `@codemirror/language` の `StreamLanguage` を `EditorView`、`setup` と一緒に公開する。

Web 版のビューポートは wgpu で描画し、グリッドの数値には組み込み字形を使う。

## オフラインとインストール

`/app/alpha/` をオンラインで一度開くと、サービスワーカーが画面、Wasm、初期シーン、STL ワーカーなどを保存する。CodeMirror は初回の読み込みに成功したモジュールをキャッシュする。CDN に接続できない場合も標準のテキスト欄で編集できる。編集中のシーンは IndexedDB に保存する。

対応ブラウザではメニューからアプリとしてインストールできる。オフラインでもプレビューと STL 書き出しには WebGPU が必要。サービスワーカーは HTTPS または localhost で動作する。ビルドを更新した場合は、新しいキャッシュの準備ができ、旧版を開いている画面を閉じると切り替わる。

## 公開

`6ca.me` を管理する Cloudflare アカウントを使う。`npm run deploy` は Wasm をビルドしてからデプロイする。

```sh
npm run deploy -- --dry-run
npx cf auth login
npm run deploy
```
