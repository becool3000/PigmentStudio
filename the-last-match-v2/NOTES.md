# The Last Match, second version

A redo of `../the-last-match`, which stays as it was. About 20 seconds, six shots:

1. Wide: a tiny figure under a huge rock in the storm.
2. Hands: the box slides open, one match inside.
3. Strike: the first try fails, the second catches.
4. Face: three-quarter view, revealed as the light grows.
5. Gust: the flame nearly dies, a hand cups it, it recovers.
6. Wide again: one warm dot in the blue, then black and kindling.

**Status:** animated, with sound. The film is `film/the-last-match.mp4`: 22 seconds, 1920 × 1080, 24 frames a second.

## How a picture is made

- `maquette.py`, `forms.py`, `hand.py` and `scenes.py` model and light each shot as a simple clay scene. This is only a reference, like a painter's model.
- `painter.py` paints it in Pigment Studio: a limited palette mixed by Studio's `mix`, large brushes before small ones, and a capture after every pass to decide what to correct.
- Fur, beard, flame, eye highlights and snow are separate strokes on top.

```
python scripts/stills.py face      # or hands, wide. Needs refs/<name>.npz from scripts/refs.py
```

## How the film is made

The scenes are animated like paint on glass: every drawing goes over the one before, and only what changed is painted again.

- `shots.py` is the timing sheet: poses, light, flame and length of every shot. Scene drawings change 12 times a second.
- `animate.py` paints the drawings of one shot into `frames/`. Existing drawings are kept, so delete one to paint it again.
- `sheets.py` paints the snow and flames as separate see-through sheets into `sheets/`.
- `film.py` lays them over each other, moves the camera, adds the glow around the flame and the final fade, and writes the film.
- `sound.py` makes the wind, match, crackle and music from noise and plucked strings. No recordings are used.
- `fingers.py` counts visible digits through the film, and `flicker.py` measures paint that moves where nothing should.

```
cd scripts
python shots.py refs storm,box,strike,face,gust,light
sh queue.sh storm box strike face gust light
python sheets.py snow
python sheets.py flames strike,face,gust,light
python sound.py
python film.py
```

A change to a pose in `shots.py` gives that drawing a new name, so only changed drawings are modelled and painted again.
Painting the whole film takes about two hours. Run one shot at a time: a Studio session grows to about 8 GB, and two at once ran out of memory on 16 GB.
`animate.py` therefore starts a new canvas when a drawing changes most of the picture anyway.

## Rules

- Hands come from the skeleton in `hand.py`. `hand.count` must find five visible digits on every hand before it is painted.
- Snow blows from the right in the wide and hand shots, and from the left in the face shots, where the hand has to shelter the flame.
- The hand and the match have to be placed in the same space, or the match floats.
- Fire is painted over dry white, or it dries dull.
