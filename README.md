# MPE Studio

Desktop helper for building and testing LogRhythm MPE parsers. It ships as one executable.

## Tabs

1. **Offline Regex Tester** — write a regular expression, import logs manually, from a text file, or from a LogRhythm `.llx` export, and test them without a database.
2. **Database Rule Builder** — connect to `LogRhythmEMDB` with a SQL username and password, open or create a rule, test it, and save custom rules and rule order back to the database. System rules are read-only and can be cloned as custom rules.
3. **Community Parsers** — experimental. Viewing, uploading, and downloading shared parsers is not ready yet.

## What version 2 does

- Expands LogRhythm tags such as `<sip>` and tests `.NET`-style named groups, including dual tags such as `(?<tag2.login>...)`
- Colors the regular expression, the selected log, and captured fields
- Shows the Rule Builder Test Results summary after Test All
- Imports LogRhythm `.llx` files
- Browses rules for a log message source type, with SortOrder, MPERuleID, MPERuleRegexID, Name, Regex, SortAbove, AutoSort, RuleStatus, and Type
- Reorders rules with the up and down arrows, then saves the order
- Tests one rule, or Test All Rules for the selected log source type
- Edits sub-rules and their mapping conditions on the database tab

## Build

```bash
cargo build --release
```

On Windows the executable is `target\release\mpe-studio.exe`.

## Run

1. Start MPE Studio.
2. Use tab 1 to test a regular expression offline.
3. Use tab 2, choose **Connect to Database**, and enter the SQL Server, database (`LogRhythmEMDB`), username, and password.
4. Open a rule, or create a new one, test it, then choose **Save to Database**.

Saving writes to `LogRhythmEMDB`. Use a SQL login that can update MPE rules. Tab 1 never connects to the database.
