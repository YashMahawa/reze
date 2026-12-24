# Study notes

For notes someone has to understand, remember and use: lectures, textbooks, courses, professional exams, languages, onboarding. Follow [writing-notes.md](writing-notes.md) for structure and syntax; this adds what makes learning stick.

## Establish only what is missing

Infer the subject, level, sources, goal and format from the request. Ask one to three questions at most, together: what exactly is covered, how deep, and whether questions need separate solutions. Use supplied lectures as the boundary of the syllabus and past papers for the depth. Do not add topics from outside it.

## Teach each idea in this order

1. **Question.** What problem does this solve? One sentence.
2. **Intuition.** The plain-language picture, or a comparison to something already known.
3. **Precise statement.** The definition, rule or formula, with every symbol, unit and condition named.
4. **Worked example.** Real numbers or a real case, one step per line, with the reason for any step that is not obvious.
5. **Meaning.** What the result tells you, and how to check it is sensible.
6. **Trap.** The usual mistake and how to spot it, when there is one.

Skip a stage only when it would be empty. For subjects without calculation, the worked example is a case, a passage, a date in context or an argument taken apart.

The step people get stuck on is the one that was left out. Say why the denominator has that value, why the case splits, why this method and not its neighbour.

## Make it memorable

- **Chunk it.** Three to five ideas per section. Split longer ones.
- **Let the reader recall.** End a section with one to three questions whose answers are folded. Ask for *why*, *what if* and *which method*, not only definitions.
- **Contrast neighbours.** Put ideas that get confused in one table: when to use each, what differs, a telltale sign.
- **Come back.** Reuse an earlier idea in a later example, and mix question types at the end instead of grouping them by section.
- **Fade the help.** Give one example in full, a second with the last step missing, then a question alone.
- **Pair words and pictures.** Put the figure next to the sentence that explains it, using the same names and symbols.
- **One picture per idea.** A figure that needs a paragraph of legend is two figures.
- **Close with a sheet.** For a long topic, end with a half-page summary: key results, when each applies, common traps.

A section can look like this:

````md
## Why bigger samples settle down

A survey of 10 people jumps around; a survey of 1,000 barely moves. The
**standard error** measures that jumpiness:

$$SE=\frac{s}{\sqrt{n}}$$

Here $s$ is the spread of the data and $n$ is the number of people asked.

**Example.** With $s=12$ and $n=36$:

$$SE=\frac{12}{\sqrt{36}}=2$$

So the average typically lands about 2 units from the truth.

> [!warning] Halving the error costs four times the data
> $n$ sits under a square root, so doubling it only helps by a factor of 1.4.

> [!question] Check yourself
> How many people would bring the standard error down to 1?

> [!answer]- Answer
> $12/\sqrt{n}=1$ gives $n=144$, four times as many.
````

## Questions and solutions

Keep every question with its full original wording, data, figures and subparts. Look at the source page itself when a symbol or figure was lost in extraction.

> [!question] Q1. Short name for the question
> The full statement, including everything given and each subpart.

Follow it with a solution that could be written in an exam: the rule and why it applies, the substitution, the steps that matter, and a final answer with its unit and meaning. Explain a surprising step in a sentence. Do not write an essay before each answer. If answers should be hidden for practice, put each in `> [!solution]-`.

Mark your own practice questions as yours so nobody takes them for the original paper.

## Check

- Work every calculation again from the start, separately from the text.
- Go through the source list and confirm each topic and subpart is covered.
- Keep signs, units, symbols and conventions the same throughout, and state the course's convention where it differs from the usual one.
- Try each recall question using only the note. If the note cannot answer it, fix the note.
- Do not promise marks or claim completeness you have not checked.
- Hand over the whole note with its pictures, not excerpts. Keep coverage lists and drafts out of it.
