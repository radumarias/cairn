# Antigravity CLI (`agy`) fixtures

Envelopes for the `gemini` provider's unit tests. None was recorded from a
real `agy`: it was not installed where they were written and its login needs a
browser. They follow the field table and examples of the documented
`--output-format json` envelope
([headless mode](https://antigravity.google/docs/cli/headless), read
2026-12-12). The error texts (`authentication required` is the documented one;
the quota text is a guess) are stand-ins. Replace them with recorded output
when someone signed in runs `agy -p ... --output-format json`.
