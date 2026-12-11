# Optional replacement shaders (from VODKA)

Hand-written replacements taken unchanged from VODKA v0.5.4 (commit 901ec6c,
https://github.com/skuza-oss/vodka, GPL-3.0): the ones it has and `../replace` does not.

They are built into `shader-replace/optional/` and read only with `LARP_OPTIONAL_SHADERS=1`. A hash that
`../replace` also holds keeps that one.

Checked in Larper: all 22 compile, pass the loader's binding check against this layer's translation and make host
pipelines. Not checked: what they draw in game, and whether they are faster here. Compare a scene with the
switch off and on before keeping it.

`53bf43a0abccda0e.compute.hlsl` (the depth upscale) is from SomeRandomGame (commit bb956c5,
https://github.com/NoneNameDev/SomeRandomGame, GPL-3.0), under the same switch and with the same limits.
