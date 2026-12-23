# Fourier series

> [!tip] Why it matters
> Every periodic signal is a sum of sines and cosines. Filters, audio codecs and the FFT all start here.

A signal with period $T$ and fundamental frequency $\omega_0 = 2\pi/T$ can be written as

$$
x(t) = a_0 + \sum_{k=1}^{\infty} \left( a_k \cos k\omega_0 t + b_k \sin k\omega_0 t \right)
$$

## A square wave, term by term

![Partial sums of a square wave with one, two and thirteen odd harmonics](figures/square-wave.svg)

| Wave | $a_k$ | $b_k$ | Decay |
|---|---|---|---|
| Square | $0$ | $\frac{4}{k\pi}$ for odd $k$ | $1/k$ |
| Sawtooth | $0$ | $\frac{2(-1)^{k+1}}{k\pi}$ | $1/k$ |
| Triangle | $\frac{8}{k^2\pi^2}$ for odd $k$ | $0$ | $1/k^2$ |

> [!note] Exam shortcut
> A jump in the signal means the coefficients fall like $1/k$; a corner means $1/k^2$.

## Try it

```python
import numpy as np

t = np.linspace(-np.pi, np.pi, 1000)
x = sum(4 / (np.pi * k) * np.sin(k * t) for k in range(1, 26, 2))
print(f"Overshoot: {100 * (x.max() - 1) / 2:.1f} % of the jump")
```

## The square wave, step by step

````reze-steps
# Partial sums of a square wave
Add the odd harmonics one at a time and watch the corners appear.

## One term
$$x_1(t) = \frac{4}{\pi}\sin t$$

## Two terms
$$x_3(t) = \frac{4}{\pi}\left(\sin t + \frac{\sin 3t}{3}\right)$$

## Thirteen terms
The flat parts settle, but the overshoot at the jump stays near 9 %.
````

## Where it leads

```mermaid
flowchart LR
  A[Fourier series] --> B[Fourier transform]
  B --> C[Laplace transform]
  B --> D[DFT and FFT]
  classDef blue fill:#d6e4ff,stroke:#2f6fe0,color:#0d2a5e
  classDef gold fill:#ffe5a8,stroke:#c98a00,color:#4a3200
  classDef red fill:#ffd2cc,stroke:#d2322a,color:#5c0f0a
  classDef green fill:#c9f0d6,stroke:#1f9d55,color:#0c4425
  class A red
  class B gold
  class C blue
  class D green
```
