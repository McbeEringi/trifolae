# Trifolae

*icon goes here...*

*screenshot and code goes here...*

SDF+CSG parametric CAD

OpenAI Codexによる実装

SDF仕様: [`sdf.md`](sdf.md)
実装方針メモ: [`DESIGN.md`](DESIGN.md)

## 特徴
- Signed Distance Field ( SDF 符号付き距離関数 ) によるモデリング
	- [OpenSCAD](https://openscad.org/)風のAPI
	- 滑らかなブーリアン演算
	- スクリプト言語`Rhai`による記述
- フルGPUリアルタイムプレビュー
	- wgpu
	- レイマーチングによるレンダリング
	- 半透明描画に対応
- ポリゴン形式のエクスポート
	- stl (binay)
	- wavefront obj
- ヘッドレスキャプチャ

## 用途
- 3Dプリント
- 

## ギャラリー

*screenshot and code goes here...*

## 詳細

距離・寸法の単位はmm、座標系は右手系で+Zが上。

### 起動

ビルドにはRustとCargoが必要。GUIと画像キャプチャにはwgpuが利用できるGPU環境が必要。メッシュのCLI出力はGUIを起動せずに実行できる。

```sh
cargo run --release
```

既定では [`scene.rhai`](scene.rhai) を読み込む。ファイルを編集して保存すると、プレビューに反映される。別のスクリプトを読み込む場合は`SDF_SCENE`でパスを指定する。

```sh
SDF_SCENE=examples/part.rhai cargo run --release
```

### 操作

- 左ドラッグでカメラを回転、右ドラッグで注視点を移動
- ホイールまたはトラックパッドのスクロールでズーム
- 矢印キーまたはWASDで回転、`-`と`+`でズーム
- `O`で平行投射を切り替え。パネルから視野角、FPS上限、グリッドと軸の表示も設定できる
- パネルにwgpuの描画FPSとログを表示

### メッシュ出力

GUIではパネルからSTLまたはOBJを選び、`E`で出力する。既定形式はバイナリSTL。セル幅の既定値は0.3 mmで、CLIでは任意の値を指定できる。セル幅を小さくすると細部を再現しやすくなる一方、処理時間とファイルサイズが増える。

```sh
cargo run --release -- --export stl 0.3
cargo run --release -- --export obj 0.3
```

出力先はそれぞれ`scene.stl`、`scene.obj`。形式を省略した`--export 0.3`はバイナリSTLとして出力する。

### ヘッドレス実行

GUIを開かずに、既定カメラでビューポート画像を保存できる。幅と高さの既定値は1280×720。

```sh
cargo run --release -- --capture capture.png 1280 720
```

WESLから生成されるWGSLの検証には次を使う。

```sh
cargo run --release -- --validate-shader
```

### フォント

Linuxではfontconfigから日本語フォントを検索する。macOSとWindowsでは一般的なシステムフォントの場所を検索する。使用するフォントファイルを指定する場合は`SDF_JAPANESE_FONT`を設定する。
