# Diagrams that follow the theme

This figure was drawn in dark ink on a white page. Reze adapts its neutral ink and paper to the reading theme and keeps the coloured strokes readable. The file on disk is unchanged.

![Sampling chain](figures/sampling-chain.svg)

> [!note] Nyquist rate
> To rebuild $x(t)$ from its samples, sample faster than twice its highest frequency: $f_s > 2 f_{\max}$.

## The same pipeline as Mermaid

```mermaid
flowchart LR
    A[Microphone] --> B[Anti-alias filter]
    B --> C[ADC at 48 kHz]
    C --> D[FFT, 1024 points]
    D --> E{Peak above -40 dB?}
    E -- yes --> F[Mark the tone]
    E -- no --> G[Discard the frame]
    classDef blue fill:#d6e4ff,stroke:#2f6fe0,color:#0d2a5e
    classDef gold fill:#ffe5a8,stroke:#c98a00,color:#4a3200
    classDef red fill:#ffd2cc,stroke:#d2322a,color:#5c0f0a
    classDef green fill:#c9f0d6,stroke:#1f9d55,color:#0c4425
    class A,B blue
    class C,D gold
    class E red
    class F,G green
```

## Aliasing in one line

A tone at $f$ sampled at $f_s$ shows up at

$$
f_{\text{alias}} = \left| f - k f_s \right|, \qquad k = \operatorname{round}\!\left(\frac{f}{f_s}\right).
$$

| Tone $f$ | $f_s$ | Heard as |
|---|---|---|
| 30 kHz | 48 kHz | 18 kHz |
| 50 kHz | 48 kHz | 2 kHz |
| 10 kHz | 48 kHz | 10 kHz |
