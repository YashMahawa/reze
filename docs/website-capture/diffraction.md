# Diffraction grating

> [!tip] The one-line idea
> Every slit sends out a wavelet. They only agree at a few angles, and each colour has its own.

$$
d \sin\theta_m = m\lambda, \qquad d = \tfrac{1}{300}\ \text{mm}
$$

![White light split into blue, green and red by a grating](figures/grating.svg)

| Colour | $\lambda$ | $\theta_1$ |
|---|---|---|
| Blue | 450 nm | $7.8^\circ$ |
| Green | 550 nm | $9.5^\circ$ |
| Red | 650 nm | $11.2^\circ$ |

```python
import numpy as np

d = 1e-3 / 300  # slit spacing in metres
for name, nm in {"blue": 450, "green": 550, "red": 650}.items():
    print(name, round(np.degrees(np.arcsin(nm * 1e-9 / d)), 1))
```
