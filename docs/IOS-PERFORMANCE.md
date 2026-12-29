# iOS performance record

Measured on 30 December 2026 on an **Apple M6 Mac mini** (24 GB, macOS 27.3,
Xcode 27.3) in the iPhone 17 **simulator** (iOS 27.3), with an optimised debug
build. These are not iPhone numbers: a phone is slower than an M6, and the
simulator does not show a phone's graphics speed, heat or battery use.

`FrameMeter` (debug builds, `-frames 6000`) scrolls a whole note at 6,000
points a second, far faster than reading, and records how long the main thread
is busy in each frame. A 120 Hz screen allows 8.3 ms a frame, 60 Hz 16.7 ms.
The notes are real study notes full of formulas and tables.

## Scrolling, milliseconds per frame

| Note and mode | Direction | Mean | 95 % under | 99 % under | Longest | Frames over 8.3 ms |
|---|---|---|---|---|---|---|
| ECE, Read | down | 1.26 | 2.70 | 4.33 | 11.7 | 1 of 1,800 |
| ECE, Read | up | 1.33 | 2.77 | 4.45 | 20.2 | 1 of 1,959 |
| IML, Read | down | 1.26 | 2.66 | 4.75 | 31.6 | 3 of 1,256 |
| IML, Read | up | 1.27 | 2.61 | 4.48 | 18.1 | 1 of 1,258 |
| DSA, Read | down | 1.45 | 3.79 | 13.59 | 63.7 | 15 of 906 |
| DSA, Read | up | 1.37 | 3.28 | 12.35 | 13.8 | 12 of 908 |
| ECE, Live | down | 2.34 | 4.97 | 7.62 | 29.2 | 8 of 1,776 |
| ECE, Live | up | 2.23 | 4.48 | 6.39 | 20.3 | 4 of 1,933 |
| IML, Live | down | 3.68 | 12.51 | 17.25 | 23.3 | 240 of 1,247 |
| IML, Live | up | 1.87 | 4.21 | 5.79 | 10.7 | 2 of 1,248 |
| DSA, Live | down | 3.43 | 12.18 | 19.97 | 32.8 | 135 of 906 |
| DSA, Live | up | 2.06 | 4.15 | 13.41 | 14.8 | 17 of 907 |

Pinch zoom in Read: 0.30 to 0.34 ms a frame, longest 8.1 ms; sharpening
afterwards 1.1 to 2.1 ms.

## Before the work

| Read, scrolling down | Mean | 95 % under | Longest |
|---|---|---|---|
| ECE | 5.88 | 8.15 | 35.3 |
| IML | 5.09 | 7.05 | 53.2 |
| DSA | 5.38 | 7.01 | 49.8 |

Zooming took 3.6 to 3.7 ms a frame. Hiding or showing the bars took about 35 to
52 ms; it now stays under 16 ms (longest 15.4 ms in Read, 10.3 ms in Live).

## At rest

A note left open for 20 seconds used 0 % CPU in Read and 0.05 % in Live
(measured before the drawn-ahead rows were added). Memory after scrolling the
whole DSA note in Live: 110 MB.

## What does the work

- Rows about a screen and a half either way are drawn off the main thread into
  pictures the GPU then moves; those further away are dropped, all of them on a
  memory warning.
- Formulas about four screens ahead in the direction of travel are redrawn
  before they are needed.
- Rows and cards out of sight are built one or two to a frame.
- Nothing that changes with every frame is SwiftUI state. The bars slide; they
  are not removed and rebuilt.

## Known limits

- Live's first pass down a long note still has slow frames at this speed: iOS's
  text view paints each new stretch of text on the main thread. Going back
  over it is smooth.
- One long frame remains near the top of DSA in Read (a large card).
- Real graphics cost, heat and battery use still need a real iPhone.
