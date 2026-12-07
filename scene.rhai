// obje
int(1,[
    cylinder(20,70).move([0,0,70/2]),
    smoothness(10,||{
        sphere(10).move([0,0,45]).color("#fea4")+
        cube([15,15,15])
            .rotate([PI()/4,acos(sqrt(2.)/sqrt(3.)),0]).move([0,0,20])
            .color("#6ca8")+
        cylinder(15.,4).move([0,0,2]).color("#48f")
    })
]);


// bontan

smoothness(1,||{
    int(2,[
        circle(10).move([5,0]).rotate_extrude().color("#fc28").shell(1)+
        (
            circle(8).move([0,-4])*
            circle(8).move([0, 4])
        )
        .move([-7,0]).linear_extrude(1)
        .bend([0.04,-0.04,0]).rotate([0,PI()/8,0]).move([0,0,10])
        .color("#183c"),
        cube(50).move([0,-40/2,0]).color("#f44")
    ])
});


