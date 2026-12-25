# The Last Match, second version

A redo of `../the-last-match`, which stays as it was. About 20 seconds, six shots:

1. Wide: a tiny figure under a huge rock in the storm.
2. Hands: the box slides open, one match inside.
3. Strike: the first try fails, the second catches.
4. Face: three-quarter view, revealed as the light grows.
5. Gust: the flame nearly dies, a hand cups it, it recovers.
6. Wide again: one warm dot in the blue, then black and kindling.

**Status:** key stills only. Nothing is animated until the stills are approved.

## How a picture is made

- `maquette.py`, `forms.py`, `hand.py` and `scenes.py` model and light each shot as a simple clay scene. This is only a reference, like a painter's model.
- `painter.py` paints it in Pigment Studio: a limited palette mixed by Studio's `mix`, large brushes before small ones, and a capture after every pass to decide what to correct.
- Fur, beard, flame, eye highlights and snow are separate strokes on top.

```
python scripts/stills.py face      # or hands, wide. Needs refs/<name>.npz from scripts/refs.py
```

## Rules

- Hands come from the skeleton in `hand.py`. `hand.count` must find five visible digits on every hand before it is painted.
- Snow blows from the right, over the cliff.
- Fire is painted over dry white, or it dries dull.
