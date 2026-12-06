実装案

# SDFスクリプト リファレンス

- 距離・寸法の単位はmm
- 右手系 +Zが上
- SDFは表面で`0`, 内側で`-`, 外側で`+`

主にrhai、必要に応じてrustに実装する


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
| `Bounds2` | 2D軸平行境界ボックス 実態は`#{origin<Vec2>,size<Vec2>}` |
| `Bounds3` | 3D軸平行境界ボックス 実態は`#{origin<Vec3>,size<Vec3>}` |
| `Color` | 正規化RGBA色 実態は`Vec4` 範囲外はclamp |
| `HexColor` | `#GG`(グレースケール), `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`形式の色 |

### swizzle
`VecN`型は各要素に`xyzw`,`rgba`でアクセスできる

## 2Dプリミティブ

返値は全て`Sdf2`

### solid
| 関数 | 説明 |
|---|---|
| `circle(r<Num>)` | 円 |
| `pie(r<Num>, angle<Num>)` | 扇形 |
| `rect(size<Num\|Vec2>, round?<Num\|Vec4>=0)` | 角丸付き矩形 |
| `polygon(points[]<Vec2>)` | 任意のポリゴン |

### no-volume
| 関数 | 説明 |
| `line(a?<Vec2>=[0,0], b<Vec2>, r?<Num\|Num[2]>=0)` | 線分ab rはそれぞれの座標での径 |
| `arc(r<Num>, angle<Num>)` | 円弧 |
| `quad(a<Vec2>, b<Vec2>, c<Vec2>)` | 二次ベジェ曲線 |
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
| `torus(r, angle?<Num>=2*PI())` | トーラス |
| `quad(a<Vec3>, b<Vec3>, c<Vec3>)` | 二次ベジェ曲線 |
| `cubic(a<Vec3>, b<Vec3>, c<Vec3>, c<Vec3>)` | 三次ベジェ曲線 |

## 形状メソッド

### 共通

| メソッド | 説明 |
|---|---|
| `.domain(fn \|p:<VecN>\| -> p2<VecN>)` | 評価座標を変換 |
| `.mat(matrix<Mat{N+1}\|MatN>)` | 行列で座標変換 |
| `.translate(pos<VecN>)` | 形状を移動 `.move()` |
| `.rotate(angle<Num>)` | Z軸で回転（rad） |
| `.scale(value<Num\|VecN>)` | 一様または軸別に拡大・縮小 |
| `.bend(value<Num>)` | 撓み |
| `.displace(fn \|d:<Num>,p:<VecN>\| -> d2<Num>)` | 座標依存の値で表面を変位 |
| `.offset(value<Num>)` | 表面を膨張・収縮 |
| `.shell(thickness<Num>)` | 指定厚の殻を作成 |
| `.difference(shapes[]<SdfN>, smoothness?<Num>=0)` | 形状を差し引く `.dif()` 演算子`-`をオーバーライド |

### Sdf2 extrude

`Sdf2.method() -> Sdf3`
| メソッド | 説明 |
|---|---|
| `.linear_extrude(depth<Num>)` | 直線押し出し |
| `.rotate_extrude()` | 回転押し出し |

### Sdf3

| メソッド | 説明 |
|---|---|
| `.rotate(angle<Vec3>)` | X・Y・Z軸回りに回転（rad） |

## マテリアルメソッド
| メソッド | 説明 |
|---|---|
| `.color(color<Color\|HexColor>)` | 色を設定 |
| `.opacity(value<Num>)` | 不透明度を設定 `.alpha()` |


## 形状合成関数
`smoothness`で接合部を平滑化
0の場合は単に`min`,`max`を使う

| 関数 | 説明 |
|---|---|---|
| `union(shapes[]<SdfN>, smoothness?<Num>=0)` | 形状を結合 `uni()` 演算子`+`をオーバーライド |
| `intersection(shapes[]<SdfN>, smoothness?<Num>=0)` | 形状の共通部分を得る `int()` 演算子`*`をオーバーライド |

## ヘルパー関数

| 関数 | 説明 |
|---|---|
| `deg2rad(degrees<Num>) -> Num` | 度をラジアンに変換 |
| `hex2rgba(color<HexColor>) -> Color` | 16進カラー文字列を正規化RGBAに変換 |
| `aabb(shape<SdfN>) -> BoundsN` | 形状の境界ボックスを取得 |

## 参考資料

- [3D SDFs](https://iquilezles.org/articles/distfunctions/)
- [2D SDFs](https://iquilezles.org/articles/distfunctions2d/)
