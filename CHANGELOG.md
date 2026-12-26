# Changelog

## 0.2.0

- An adaptive schedule now lowers the difficulty when mastery is low. Before, it only ever raised it.
- `train` and `train_with_schedule` follow the progression rule. Before, one pass was always enough.
- Removed `allow_review`, `with_review` and `review_threshold`: nothing read them. `lessons_for_review` still lists weak lessons.
- `train`, `train_with_schedule`, `from_schedule`, `record_attempt` and `update_mastery` return `Result`; `status` returns `Option`.
- Inverted bounds no longer panic. NaN scores, zero attempts and oversized schedules are errors.
- A mastered lesson stays mastered, and negative best scores are kept.

## 0.1.0

First release.
