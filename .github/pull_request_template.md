## Summary

<!-- What changes and why. For upstream support: builds and classes added, upstream PRs ported. -->

## Verification

- [ ] `CI / Checks` and `CI / Hashes` are green (the hash gate replays one manifest record per class).
- [ ] Porting or performance change: label `full-verify` added and `Full verify (label)` is green.
- [ ] New classes: records added with `Tools/CiRecords.py add`; `Tools/CiRecords.py coverage` shows no `pr=0` gap.
- [ ] Docs updated where behaviour or coverage changed (English and `.ja.md` twins).

## Notes

<!-- Unusable records (upstream mismatches them too), weakly verified classes, open items. -->
