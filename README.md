# Trifolae

OpenAI Codexを用いて開発している、Rhaiスクリプトで形状を定義するSDFベースの3Dモデリングツール。

名前は、イタリア料理の「trifolati」と「forma（形）」に由来する。

## 概要

形状をスクリプトで記述し、GPUでリアルタイムに表示する。SDFの滑らかな形状合成や変形を試しながら、モデルをSTLまたはOBJとして出力できる。

次の用途に向く。

- 距離関数を使った形状の作成と見た目の確認
- Rhaiスクリプトを編集しながらの反復的なモデリング
- SDF形状からのポリゴンメッシュ生成と3Dプリント向けデータの出力

画面表示にはwgpuによるレイマーチングを使う。スクリプトの保存を検知すると形状を再読み込みし、旧形状から新形状へ短時間で補間する。メッシュ出力にはデュアルコンターリングを使う。

距離・寸法の単位はmm、座標系は右手系で+Zが上。SDFの言語仕様は [`sdf.md`](sdf.md)、実装方針は [`DESIGN.md`](DESIGN.md) を参照。

## 起動

ビルドにはRustとCargoが必要。GUIと画像キャプチャにはwgpuが利用できるGPU環境が必要。メッシュのCLI出力はGUIを起動せずに実行できる。

```sh
cargo run --release
```

既定では [`scene.rhai`](scene.rhai) を読み込む。ファイルを編集して保存すると、プレビューに反映される。別のスクリプトを読み込む場合は`SDF_SCENE`でパスを指定する。

```sh
SDF_SCENE=examples/part.rhai cargo run --release
```

## 操作

- 左ドラッグでカメラを回転、右ドラッグで注視点を移動
- ホイールまたはトラックパッドのスクロールでズーム
- 矢印キーまたはWASDで回転、`-`と`+`でズーム
- `O`で平行投射を切り替え。パネルから視野角、FPS上限、グリッドと軸の表示も設定できる
- パネルにwgpuの描画FPSとログを表示

## メッシュ出力

GUIではパネルからSTLまたはOBJを選び、`E`で出力する。既定形式はバイナリSTL。セル幅の既定値は0.3 mmで、CLIでは任意の値を指定できる。セル幅を小さくすると細部を再現しやすくなる一方、処理時間とファイルサイズが増える。

```sh
cargo run --release -- --export stl 0.3
cargo run --release -- --export obj 0.3
```

出力先はそれぞれ`scene.stl`、`scene.obj`。形式を省略した`--export 0.3`はバイナリSTLとして出力する。

## ヘッドレス実行

GUIを開かずに、既定カメラでビューポート画像を保存できる。幅と高さの既定値は1280×720。

```sh
cargo run --release -- --capture capture.png 1280 720
```

WESLから生成されるWGSLの検証には次を使う。

```sh
cargo run --release -- --validate-shader
```

## フォント

Linuxではfontconfigから日本語フォントを検索する。macOSとWindowsでは一般的なシステムフォントの場所を検索する。使用するフォントファイルを指定する場合は`SDF_JAPANESE_FONT`を設定する。
