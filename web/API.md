# Trifolae Web API

フロントエンドは DOM、スタイル、CodeMirror の初期化、ファイル選択、ダウンロードを担当する。描画とポインター操作は `/app/core/trifolae.js`、書き出しは `/app/core/export.js`、IndexedDB は `/app/lib/storage.js`、CodeMirror 用の拡張は `/app/lib/editor.js` から利用できる。

## ビューポート

```js
import { createViewport } from "/app/core/trifolae.js";

const viewport = await createViewport(canvas, {
  scene: { name: "scene.rhai", source: "sphere(10);" },
  keyboardShortcuts: false,
  onSceneResult: ({ error }) => { if (error) console.warn(error); },
  onLog: messages => console.log(...messages),
});

viewport.setPreviewResolution(50);
viewport.setScene({ name: "scene.rhai", source: "cube(20);" }, { fitCamera: true });
```

`createViewport(canvas, options)` は WebGPU の初期化完了を待ち、成功すると以下の操作を返す。初期化に失敗すると Promise が reject される。現在の Wasm 実装はページにつき一つのビューポートを起動できる。

| 操作 | 動作 |
|---|---|
| `initialPreviewResolution` | 起動時の操作中解像度。単位は % |
| `setScene({name, source}, {fitCamera = false} = {})` | シーンの更新を要求する。評価結果は `onSceneResult` に届く。失敗時は直前のプレビューを表示する |
| `resetCamera()` | カメラを初期姿勢に戻し、シーンが収まる倍率にする |
| `setCameraAxis(axis)` | `"+X"`、`"-X"`、`"+Y"`、`"-Y"`、`"+Z"`、`"-Z"` のいずれかに向ける |
| `toggleProjection()` | 透視投影と平行投影を切り替える |
| `zoomBy(logDelta)` | 倍率を対数差分で変更する。正の値はズームアウト |
| `setPreviewResolution(percent)` | 操作中解像度を 20〜100% の範囲で 5% 刻みに設定する |
| `setFocusBlur(amount)` | 注視点を基準にボケ量を 0〜24 に設定する。0 で無効 |

`scene` 以外の初期化オプションは省略できる。

- `keyboardShortcuts` は既定で `true`。`false` では Canvas のキー操作とショートカットを無効化する。ドラッグ、ホイール、ピンチは利用できる。タッチ操作に使う Canvas には CSS で `touch-action: none` を設定する。
- `onSceneReload()` は `setScene()` で指定したシーンの評価を始める直前に呼ばれる。
- `onSceneResult({error})` はシーン更新の結果を受け取る。成功時の `error` は `null`。
- `onCameraChange(axes)` は画面の右方向と上方向のワールド座標を `Float32Array` の `[rx, ry, rz, ux, uy, uz]` で受け取る。
- `onProjectionChange(orthographic)` は起動時と投影切り替え時に呼ばれる。平行投影では `true`、透視投影では `false` を受け取る。
- `onLog(messages)` は Rhai の `print` などを文字列配列で受け取る。
- `onError(error)` は起動後のビューポートエラーを受け取る。
- `onFileCommand(command)` はファイル操作の要求を `"new"` または `"open"` で受け取る。

## シェーダーと STL

```js
import { compileShader, exportStl } from "/app/core/export.js";

const wgsl = await compileShader(source);
const bytes = await exportStl(source, {
  cellSizeMm: 0.4,
  toleranceMm: 0.02,
  signal: controller.signal,
  onProgress: fraction => { progress.value = fraction; },
  allowMainThread: () => confirm("メインスレッドで書き出しますか？"),
});
```

`compileShader(source)` は WGSL を文字列で返す。ビューポートの初期化は不要。

`exportStl(source, options)` はバイナリ STL を `Uint8Array` で返す。セルサイズ `cellSizeMm` を指定する。許容誤差 `toleranceMm` の既定値は `0`。進捗は 0〜1 で通知し、`AbortSignal` で中断できる。Worker が利用できない場合、`allowMainThread()` が `true` を返せばページ側で続行する。この関数は Promise も返せる。実行先は `onExecution("worker" | "main")`、Rhai の出力は `onLog(string[])` で受け取れる。

## IndexedDB

```js
import { createSceneStore } from "/app/lib/storage.js";

const store = createSceneStore();
const { scenes, active } = await store.loadWorkspace();
await store.saveScene({ id: crypto.randomUUID(), name: "scene.rhai", source: "sphere(10);" });
```

`createSceneStore({ databaseName = "trifolae" } = {})` は IndexedDB を使う保存先を返す。既定名では現行版と同じ保存データを使う。別の名前を指定すると、同一オリジン内で保存先を分けられる。

`loadWorkspace()` はシーン一覧と最後に保存したシーンの ID を返す。`saveScene(scene)` は同じ ID のシーンを更新し、その ID を最後に保存したシーンとして同じトランザクションで記録する。同じ保存先インスタンスへの保存要求は呼び出し順に処理する。

## CodeMirror

```js
import * as cm from "https://cm.6ca.me/index.mjs";
import { createRhaiExtensions } from "/app/lib/editor.js";

const editor = new cm.EditorView({
  parent: editorElement,
  doc: source,
  extensions: [...createRhaiExtensions(cm), cm.setup, cm.touchPanel()],
});
```

`createRhaiExtensions(cm)` は Rhai の色分け、Trifolae の関数・メソッド・引数補完、候補選択中の Tab 確定を返す。既定の Tab 操作を持つ拡張より前に置く。CodeMirror は呼び出し側から渡したインスタンスを使う。必要なエクスポートは `StreamLanguage`、`EditorSelection`、`acceptCompletion`、`startCompletion`、`keymap`。
