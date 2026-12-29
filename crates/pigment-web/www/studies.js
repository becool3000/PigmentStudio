// Original agent-authored pressure paths. Every mark uses the live oil brush.
export function study(kind) {
  const marks = [];
  const mark = (pigment,size,...path) => marks.push({pigment,size,path});
  if (kind === "assets") {
    // Three faceted pickups with a common silhouette and upper-left light.
    for (const [x,dark,body,glint] of [[200,5,4,0],[512,3,2,1],[824,6,1,0]]) {
      mark(7,74,[x,297],[x-110,445],[x,710],[x+110,445],[x,297]);
      for (let i=-2;i<=2;i++)
        mark(i<0?body:dark,85,[x+i*15,350],[x+i*41,448],[x,664]);
      mark(body,45,[x-85,449],[x,654],[x-32,450],[x,352]);
      mark(glint,28,[x-78,435],[x-17,354],[x-43,427],[x-78,435]);
      mark(0,12,[x-77,450],[x-35,453],[x-4,613,.12]);
      mark(0,16,[x-42,411,.2],[x-42,448],[x-42,484,.15]);
      mark(0,12,[x-78,448,.2],[x-42,448],[x-8,448,.2]);
    }
  } else {
    // A flowering branch in cobalt and vermilion.
    mark(5,46,[95,924],[272,776],[490,515],[729,274],[904,180,.1]);
    mark(4,24,[321,717],[348,486],[295,241,.1]);
    mark(5,17,[474,542],[703,518],[923,380,.12]);
    for (const [x,y,dx,dy] of [[226,815,-120,-170],[280,772,214,-28],[343,582,-188,-148],
      [340,512,113,-229],[310,342,-151,-93],[532,473,-14,-243],[617,389,204,-73],
      [704,300,-24,-172],[778,235,156,-21],[692,520,167,111],[780,466,156,-12]]) {
      mark(4,92,[x,y,.14],[x+dx*.44,y+dy*.34,.94],[x+dx,y+dy,.08]);
      mark(0,9,[x,y,.6],[x+dx*.52,y+dy*.45,.45],[x+dx*.88,y+dy*.84,.1]);
    }
    const firstFlower = marks.length;
    const flowers = [[324,269,89],[603,417,104],[825,427,66],[461,599,75],[810,212,53]];
    for (const [x,y,r] of flowers) {
      for(let i=0;i<5;i++){
        const a=i*2*Math.PI/5+x;
        mark(i%2?2:3,r*.87,[x,y,.25],[x+r*Math.cos(a),y+r*Math.sin(a),.95]);
      }
    }
    marks[firstFlower].dry = true;
    const firstCenter = marks.length;
    for (const [x,y,r] of flowers) {
      mark(1,r*.75,[x-r*.08,y],[x+r*.08,y]);
      mark(0,r*.23,[x-r*.09,y-r*.12]);
    }
    marks[firstCenter].dry = true;
  }
  return marks;
}
