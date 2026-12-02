# Decision records

One file per decision, named `YYYY-MM-DD-short-slug.md` (the date the decision was made). Never rewrite an old record: when a decision changes, add a new record and set the old one's status to `superseded by <file>`.

Template:

```markdown
# <Decision title>

- Date: YYYY-MM-DD
- Status: proposed | accepted | superseded by <file>

## Decision

What was chosen.

## Why

The reason, and the alternatives that lost.

## Follow-up

Anything still owed (optional).
```
