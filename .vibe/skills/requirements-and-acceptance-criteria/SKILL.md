---
name: requirements-and-acceptance-criteria
description: "Turns vague feature requests into implementable requirements, edge cases, and measurable acceptance criteria."
---

# Requirements and Acceptance Criteria

## Procedure
1. Identify the user, problem, desired outcome, and workflow.
2. Separate functional requirements, non-functional requirements, constraints, assumptions, and out-of-scope items.
3. Convert each requested behavior into a testable statement.
4. Define normal, boundary, invalid, failure, recovery, and permission scenarios.
5. Identify data ownership, validation rules, state transitions, audit needs, and integration contracts.
6. Check backward compatibility and migration implications.
7. Resolve ambiguities that could change architecture, security, cost, or data behavior before implementation.

## Acceptance criteria
Use observable language such as:
- Given a valid authorized user, when they submit a valid record, then it is saved and appears in the correct view.
- Given invalid input, when submitted, then the system rejects it with a useful message and does not persist partial data.
- Given a network interruption, when synchronization resumes, then no duplicate or lost records are created.

## Output
Provide scope, assumptions, requirements, acceptance criteria, edge cases, dependencies, risks, and a verification plan. Do not turn every request into a lengthy specification; scale detail to task size.
