# Ternary Curriculum

Curriculum learning for ternary agents — **progressively harder environments** that train better strategies. Generates lesson sequences with configurable difficulty schedules (linear, exponential, adaptive), tracks mastery per lesson, and produces structured training reports.

## Why It Matters

Reinforcement learning agents trained on fixed difficulty often converge to local optima. **Curriculum learning** — introduced by Bengio et al. (2009) — starts with easy tasks and progressively increases difficulty, mimicking how humans and animals learn. The result: faster convergence, better final performance, and more robust generalization.

For ternary agents (whose actions are {-1, 0, +1}), curriculum learning is especially impactful because the ternary action space is small enough that individual lessons have clear, measurable outcomes — pass/fail/inconclusive — enabling precise mastery tracking.

The mathematical foundation: if $\pi_\theta(a|s)$ is the agent's policy and $D(\theta, d)$ is the expected return at difficulty $d$, then curriculum learning optimizes:

$$\max_\theta \int_0^1 D(\theta, d) \cdot w(d) \, dd$$

where $w(d)$ is the curriculum schedule — a weighting function over difficulty levels.

## How It Works

### Difficulty Schedules

**Linear**:
$$d(i) = d_{\text{start}} + (d_{\text{end}} - d_{\text{start}}) \cdot \frac{i}{S}$$

**Exponential**:
$$d(i) = d_{\text{start}} \cdot \left(\frac{d_{\text{end}}}{d_{\text{start}}}\right)^{i/S}$$

**Adaptive**: moves with the mastery rate $\rho$, in steps of $\Delta = (d_{\text{end}} - d_{\text{start}}) / S$:

$$d_{t+1} = \begin{cases} d_t + \Delta & \rho_t > 0.8 \;\text{(harder)} \\ d_t - \Delta & \rho_t < 0.4 \;\text{(easier)} \\ d_t & \text{otherwise} \end{cases}$$

and stays between the two bounds. A generated schedule has `S` lessons at $i = 0 \ldots S-1$, so the last one is one step short of $d_{\text{end}}$.

### Mastery Tracking

Each lesson has a success threshold $\theta$ and max attempts $M$. The tracker records:

| Status | Condition |
|--------|-----------|
| NotStarted | 0 attempts |
| InProgress | < threshold met, attempts < M |
| Mastered | the progression rule is met |
| Failed | attempts = M without mastery |

Mastery rate across the curriculum: $\rho = M_{\text{mastered}} / N_{\text{lessons}}$.

### Progression Rules

| Rule | Advancement Criterion |
|------|----------------------|
| PassOnce | Score ≥ threshold once |
| ConsecutivePasses(n) | n consecutive passes |
| AverageScore | Mean score ≥ threshold |

### Complexity

| Operation | Time |
|-----------|------|
| `DifficultySchedule::difficulty_at(i)` | O(1) |
| `MasteryTracker::record_attempt(i, score, lesson)` | O(1) |
| `CurriculumTrainer::train(F)` | O(L · A) — L lessons, A avg attempts |
| `train_with_schedule(schedule, F)` | O(S · A) — S schedule steps |

## Quick Start

```rust
use ternary_curriculum::{Curriculum, DifficultySchedule, CurriculumTrainer, Lesson};

// Build a curriculum from a schedule
let schedule = DifficultySchedule::linear(0.1, 1.0, 5);
let curriculum = Curriculum::from_schedule("agent-training", &schedule).unwrap();
let mut trainer = CurriculumTrainer::new(curriculum);

// Train with a scoring function
let result = trainer.train(|lesson, state| {
    // Your training logic here — returns score 0.0..1.0
    // Higher difficulty → harder environment
    let difficulty = lesson.difficulty;
    if difficulty < 0.3 { 1.0 }      // easy → pass
    else if difficulty < 0.7 { 0.6 }  // medium → marginal
    else { 0.2 }                       // hard → fail
}).unwrap();

println!("{}", result.summary());
// "Curriculum 'agent-training': 5/5 lessons completed, 20.0% mastery, ..."
```

## API

### Schedule

| Type/Method | Description |
|-------------|-------------|
| `DifficultySchedule::linear(start, end, steps)` | Linear ramp |
| `DifficultySchedule::exponential(start, end, steps)` | Exponential ramp |
| `DifficultySchedule::adaptive(start, end, steps)` | Mastery-driven ramp |
| `.difficulty_at(i) → f64` | Difficulty at step i |
| `.update_mastery(rate) → Result` | Adjust adaptive schedule |

### Curriculum

| Type/Method | Description |
|-------------|-------------|
| `Lesson::new(index, difficulty)` | Build a lesson |
| `Curriculum::new(name)` | Empty curriculum |
| `Curriculum::from_schedule(name, schedule)` | Auto-generate lessons |
| `CurriculumTrainer::new(curriculum)` | Create trainer |
| `.train(F) → CurriculumResult` | Train through all lessons |
| `.train_with_schedule(schedule, F) → CurriculumResult` | Train with dynamic schedule |

### Results

| Type/Method | Description |
|-------------|-------------|
| `CurriculumResult` | Full training report |
| `.mastery_rate() → f64` | Fraction of lessons mastered |
| `.fully_mastered() → bool` | All lessons passed |
| `.summary() → String` | Human-readable report |

## Architecture Notes

The curriculum system implements the **γ + η = C** conservation principle through learning dynamics:

- **γ (structure)**: the lesson sequence — ordered, with fixed difficulty progression
- **η (dynamics)**: the agent's performance — the score stream that determines advancement
- **C**: not something the code checks. A run ends when every lesson has been mastered or has used its attempts.

The adaptive schedule raises the difficulty when recent lessons were mastered and lowers it when they were not.

## References

- Bengio, Y. et al. (2009). *Curriculum Learning*. ICML. — The foundational paper.
- Graves, A. et al. (2017). *Automated Curriculum Learning for Neural Networks*. arXiv:1704.03003.
| Narvekar, S. et al. (2020). *Curriculum Learning for Reinforcement Learning Domains: A Framework and Survey*. JMLR.
| Elman, J.L. (1993). *Learning and Development in Neural Networks: The Importance of Starting Small*. Cognition.

## License: MIT
