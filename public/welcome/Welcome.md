# The Paper Boat

![A folded paper boat sails under a red sun](assets/welcome-paper-boat.png)

Somebody folded this note into a boat and sent it to you. It floats, it does a little maths, and it can be taken apart. **Poke everything.** You can't sink it.

> [!tip] Three ways aboard
> Switch at the top of the window: **Read** to sit back, **Live** to write on the page itself, **Source** to see the plain Markdown underneath.

![The parts of the boat: Read is the sail, Live is the deck, Source is the planks](assets/welcome-boat-anatomy.svg)

It's the same boat every time, and the same plain file in a folder you own.

## Fold your own

Any sheet of paper will do. Step through with the arrows or a sideways swipe, or open it full screen and prop it up while you fold.

````reze-steps
# One sheet, five folds

## Fold it in half

![A sheet folding in half, top to bottom](assets/welcome-fold-1.svg)

Bring the top edge down to the bottom. Keep the fold at the **top**.

## Bring the corners in

![Both top corners folding to the middle](assets/welcome-fold-2.svg)

Fold both top corners to the centre line. Each one turns exactly $45^\circ$.

## Turn up the brims

![The lower strips folding up on both sides](assets/welcome-fold-3.svg)

One strip goes up on the front, the other on the back. You now have a **hat**. Wear it if nobody is looking.

## Open it into a diamond

![The hat opened into a diamond, its lower point folding up](assets/welcome-fold-4.svg)

Put your thumbs inside the hat and pull until it lies flat the other way. Fold the lower point up, front and back, then open it the same way once more.

## Pull

![The two points pulling apart into a boat](assets/welcome-fold-5.svg)

Take the two loose points at the top and pull them apart, slowly. *There she is.*
````

## Why it floats

![The paper boat rocking on the evening waves](assets/welcome-sailing.gif)

The sea pushes up with $F = \rho g V$, where $V$ is the water the boat has moved aside. A boat settles until that push matches its weight:

$$
\underbrace{\rho\,g\,V}_{\text{the sea, pushing up}} = \underbrace{m\,g}_{\text{the boat, pressing down}}
$$

So it sinks just far enough to move $V = m/\rho$ of water, and no further.

> [!question]- A 5 g boat carries four 10 g coins. How much water does it move?
> The boat and its cargo have a mass of $m = 5 + 4\times 10 = 45\ \mathrm{g}$, and water is $\rho = 1\ \mathrm{g/cm^3}$, so
>
> $$V = \frac{45}{1} = 45\ \mathrm{cm^3}$$
>
> That's about three tablespoons of sea. Click this title again to fold the answer away: handy for quizzing yourself.

## Make some waves

Drag the sliders and watch the water.

```reze-chart
{
  "title": "The sea today",
  "x": { "min": 0, "max": 12, "label": "distance" },
  "y": { "min": -4, "max": 4, "label": "height" },
  "series": [
    { "name": "swell", "expression": "a * Math.sin(k*x)" },
    { "name": "swell and chop", "expression": "a * Math.sin(k*x) + c * Math.sin(5*x)" }
  ],
  "sliders": [
    { "name": "a", "label": "Swell", "min": 0.2, "max": 3, "step": 0.1, "value": 1.6 },
    { "name": "k", "label": "Waves", "min": 0.4, "max": 2.5, "step": 0.1, "value": 1 },
    { "name": "c", "label": "Chop", "min": 0, "max": 1, "step": 0.05, "value": 0.25 }
  ]
}
```

Now steer. Press **Run**, then change the `4` and run it again.

```python
from math import sin

for mile in range(9):
    drift = 12 + round(9 * sin(mile / 4 * 3))
    print("~" * drift + r"\__/" + "~" * (22 - drift))
```

Code only runs when you ask it to.

## The captain's log

| When you want to | On a computer | On a phone |
|---|---|---|
| Find a word | `Ctrl` `F` | The magnifier at the top |
| Study without distractions | `F11` | The full screen button |
| Look closely at a picture | Click it | Tap it |
| Hand it to someone | Export as PDF | Export as PDF |

On a Mac, use `Cmd` for `Ctrl`.

## Before you sail

- [x] Open the note
- [ ] Tick this box
- [ ] Open the folded question
- [ ] Run the code
- [ ] Fold a real boat
- [ ] Open a folder of your own notes

This note is yours now. Change it, keep it or throw it overboard. When you're ready, start a new one and write the first line badly; that's what the second line is for.

More to explore: [the Reze website](https://reze.vexlor.dev) · [the source code](https://github.com/YashMahawa/reze) · [back to the folding](#fold-your-own)

One last thing. Every crew needs a sea shanty, and this is the captain's favourite:

[![The captain's favourite sea shanty](https://img.youtube.com/vi/dQw4w9WgXcQ/hqdefault.jpg)](https://www.youtube.com/watch?v=dQw4w9WgXcQ)
