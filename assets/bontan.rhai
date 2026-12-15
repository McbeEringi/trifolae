smoothness(1,||{
    int(2,[
        circle(10).rotate_extrude(5).color("#fc28").shell(1)+
        (
            circle(8).moveY(-4)*
            circle(8).moveY( 4)
        )
        .moveX(-7).linear_extrude(1)
        .bend([0.04,-0.04,0]).rotateY(PI()/8).moveZ(10)
        .color("#183c"),
        cube(50).moveY(-40/2).color("#f44")
    ])
}).scale(5);


