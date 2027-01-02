(function(){
 var c=app.project.items.addComp("Plain",960,540,1,6,30);
 c.layers.addSolid([0.09,0.12,0.18],"Background",960,540,1,6);
 for(var i=0;i<10;i++){
    var s=c.layers.addSolid([.19+i*.07,.45,.83-i*.05],"Box "+i,80,54,1,6);
    var p=s.property("ADBE Transform Group").property("ADBE Position");
    p.setValueAtTime(0,[63+i*75,48+i*46]);
    p.setValueAtTime(6,[891-i*67,475-i*43]);
 }
 c.layers.addSolid([.92,.47,.12],"Control",156,122,1,6);
 return c.name;
})();
