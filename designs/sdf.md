# SDFスクリプト リファレンス

- 距離・寸法の単位はmm
- 右手系 +Zが上
- SDFは表面で`0`, 内側で`-`, 外側で`+`

実装は主にRhaiで行い、必要に応じてRustに追加する。まずmapを受け取る関数を実装し、そのラッパーを用意する。可変引数では、可能なら軽量な実装を使う。

必要に応じて`Sdf2`は`.linear_extrude(1)`で`Sdf3`に暗黙変換される。

`no-volume`関数は中心線または輪郭までの符号なし距離を返す。正の`.offset(r)`で半径`r`の体積を与える。


## 型

| 型 | 説明 |
|---|---|
| `Num` | 浮動小数点数 `float` . `int`からも暗黙に変換 |
| `Vec2` | 2Dベクトル |
| `Vec3` | 3Dベクトル |
| `Vec4` | 4Dベクトル |
| `Mat2` | 2×2変換行列 |
| `Mat3` | 3×3変換行列 |
| `Mat4` | 4×4変換行列 |
| `Sdf2` | XY平面上の2D形状 |
| `Sdf3` | 3D形状 |
| `Color` | 正規化RGBA色 実態は`Vec4` 範囲外はclamp |
| `HexColor` | `#GG`(グレースケール), `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`形式の色 |
<!-- | `Bounds2` | 2D軸平行境界ボックス 実態は`#{origin<Vec2>,size<Vec2>}` | -->
<!-- | `Bounds3` | 3D軸平行境界ボックス 実態は`#{origin<Vec3>,size<Vec3>}` | -->

### swizzle
`VecN`の各要素には`xyzw`または`rgba`でアクセスできる。

## 2Dプリミティブ

返値は全て`Sdf2`

### solid
| 関数 | 説明 |
|---|---|
| `circle(r<Num>)` | 円 |
| `pie(r<Num>, angle<Num>)` | 扇形 |
| `rect(size<Num\|Vec2>, round?<Num\|Vec4>=0)` | 角丸付き矩形 |
| `polygon(points[]<Vec2>)` | 任意のポリゴン |

`rect`の角丸は`Vec4`で左上、右上、右下、左下の順に指定する。角度の単位はラジアン。

### no-volume
| 関数 | 説明 |
|---|---|
| `line(a?<Vec2>=[0,0], b<Vec2>, r?<Num\|Num[2]>=0)` | 線分ab rはそれぞれの座標での径 |
| `arc(r<Num>, angle<Num>)` | 円弧 |
<!-- | `quad(a<Vec2>, b<Vec2>, c<Vec2>)` | 二次ベジェ曲線 | -->
<!-- | `cubic(a<Vec2>, b<Vec2>, c<Vec2>, c<Vec2>)` | 三次ベジェ曲線 | -->

## 3Dプリミティブ

返値は全て`Sdf3`

### solid
| 関数 | 説明 |
|---|---|
| `sphere(r<Num>)` | 球 |
| `cube(size<Num\|Vec3>,round?<Num>=0)` | 角丸付き直方体 |
| `cylinder(r<Num>, h<Num>, round?<Num>=0)` | 円柱 |
| `cone(r1<Num>, r2?<Num>=0, h<Num>)` | 円錐/円錐台 |

### no-volume
| 関数 | 説明 |
|---|---|
| `line(a?<Vec3>=[0,0,0], b<Vec3>, r?<Num\|Num[2]>=0)` | 線分ab rはそれぞれの座標での径 |
| `torus(r<Num>, angle?<Num>=2*PI())` | XY平面上の円弧状の中心線。angleで弧の範囲を指定 |
<!-- | `quad(a<Vec3>, b<Vec3>, c<Vec3>)` | 二次ベジェ曲線 | -->
<!-- | `cubic(a<Vec3>, b<Vec3>, c<Vec3>, c<Vec3>)` | 三次ベジェ曲線 | -->
<!-- Temporarily disabled: expensive sampled centerline evaluation. -->
<!-- | `torus_knot(r_maj<Num>,pq<Int[2]>)` | (p,q)型トーラス結び目。`r_min=r_maj/2` | -->
<!-- | `torus_knot(r_maj<Num>,r_min<Num>,pq<Int[2]>)` | `r_min`を指定した(p,q)型トーラス結び目 | -->

<!-- トーラス結び目の中心線は`((r_maj + r_min cos(qt)) cos(pt), (r_maj + r_min cos(qt)) sin(pt), r_min sin(qt))`です。`p`と`q`は1〜32の互いに素な整数です。断面の太さは`.offset(r)`で指定します。 -->

## 形状メソッド

### 共通

| メソッド | 説明 |
|---|---|
| `.mat(matrix<Mat{N+1}\|MatN>)` | 行列で座標を変換 |
| `.translate(pos<VecN>)` | 形状を移動 (`.move()`) |
| `.rotate(angle<Num>)` | Z軸回りに回転 (rad) |
| `.scale(value<Num\|VecN>)` | 一様または軸別に拡大・縮小 |
| `.bend(value<VecN>)` | 座標に応じて回転 |
| `.elongate(value<VecN>)` | 符号を保って各軸に引き伸ばす |
| `.offset(value<Num>)` | 表面を膨張・収縮 |
| `.shell(thickness<Num>)` | 指定厚の殻を作る |
| `.difference(shapes[]<SdfN>, smoothness?<Num>=closure_smoothness)` | 形状を差し引く。演算子は`-` |
<!-- | `.domain(fn \|p:<VecN>\| -> p2<VecN>)` | 評価座標を変換 | -->
<!-- | `.displace(fn \|d:<Num>,p:<VecN>\| -> d2<Num>)` | 座標依存の値で表面を変位 | -->

`.mat()`は行優先（row-major）の行列を受け取る。行列と座標の列ベクトルの積で変換し、平行移動は最終列に置く。行配列または行優先の一次元配列で指定する。

`.bend([kx,ky])`は角度`kx*p.x + ky*p.y`でXY平面内を回転する。`Sdf3`では各成分が対応する平面内の回転量を表す。

### Sdf2 extrude

`Sdf2`の押し出しメソッドは`Sdf3`を返す。

| メソッド | 説明 |
|---|---|
| `.linear_extrude(depth<Num>)` | Z方向に直線押し出し |
| `.rotate_extrude(offset?<Num>=0)` | Xを半径、Yを高さとしてZ軸回りに回転 |

### Sdf3

| メソッド | 説明 |
|---|---|
| `.translate(z<Num>)` | 形状をZ軸方向に移動 `.move()` |
| `.rotate(angle<Vec3>)` | X,Y,Z軸回りに回転 (rad) |
| `.bend(value<Vec3>)` | X,Y,Z軸まわりのbend量を指定 |


## マテリアルメソッド
| メソッド | 説明 |
|---|---|
| `.color(color<Color\|HexColor>)` | 色を設定 |
| `.opacity(value<Num>)` | 不透明度を設定 `.alpha()` |


## smoothness()

`smoothness(value<Num>, fn() -> SdfN) -> SdfN`
クロージャ内のCSGで使うsmoothnessの既定値を設定する。終了時に元の値へ戻り、入れ子にも対応する。

```rhai
smoothness(2.0, || {
    sphere(10) + cube(8).translate([8, 0, 0])
})
```

## 形状合成関数

入力が1形状なら、その形状をそのまま返す。

| 関数 | 説明 |
|---|---|
| `union(shapes[]<SdfN>, smoothness?<Num>=closure_smoothness)` | 形状を結合。演算子は`+` |
| `intersection(shapes[]<SdfN>, smoothness?<Num>=closure_smoothness)` | 形状の共通部分。演算子は`*` |

## ヘルパー関数

| 関数 | 説明 |
|---|---|
| `deg2rad(degrees<Num>) -> Num` | 度数法を弧度法に変換 |
| `hex2rgba(color<HexColor>) -> Color` | 16進カラー文字列を正規化RGBAに変換 |
| `morph(a<SdfN>, b<SdfN>, x<Num>) -> SdfN` | sdf a,bの値をxで線形補完する xのclampは行わない |
<!-- | `aabb(shape<SdfN>) -> BoundsN` | 形状の境界ボックスを取得 | -->

## 参考資料

- [3D SDFs](https://iquilezles.org/articles/distfunctions/)
- [2D SDFs](https://iquilezles.org/articles/distfunctions2d/)
