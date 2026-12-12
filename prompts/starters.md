<!--
Starter questions for the "Starter questions" button.

Format: each "## " heading starts one starter.
  - The heading is the title shown in the menu.
  - A line that starts with "> " right under the heading is the short description.
  - Everything else is the prompt that fills the text box.
  - Text in [SQUARE BRACKETS] is a placeholder. The page selects the first one so the
    user can type over it.

The questions are generic on purpose. They must make sense for any repository:
front end, back end, mobile, library, or a folder with several services.
-->

## Map the architecture
> The main parts, how they talk, and where state lives.

Map the architecture of this code.

Start from the real entry points: main functions, HTTP routes, CLI commands, queue consumers, scheduled jobs, UI pages. Follow each one into the code it calls.

Then show:
1. The main parts, and what each one is responsible for.
2. How the parts talk to each other (function call, HTTP, queue, shared database, file).
3. Where state lives (databases, caches, files, external services).
4. One ASCII diagram of the whole system.

Use real file paths and line numbers. Say which parts you read and which parts you only assume.

## Trace one workflow
> Follow one workflow from the first entry point to the last effect.

Where is the workflow for [DESCRIBE THE WORKFLOW, for example: a user resets a password]?

Trace it step by step, from the first entry point to the last effect (a database write, a message sent, a response returned). For each step give the file, the function, and what it does.

Draw the workflow as an ASCII diagram. Point out retries, error handling, and anything that surprised you.

## Will it handle 5x the load?
> What breaks first when the workload grows five times.

Is this architecture right for 5 times today's workload?

Find the request paths and background jobs that carry the most load. For each one, find what limits it: database queries, locks, single-threaded parts, fixed pool sizes, blocking calls to other services, queues or memory without a limit.

List the first things that will break, in order, with the evidence in the code. Separate what the code proves from what needs production numbers. Say which numbers we should measure before we decide.

## Find the key decisions
> The decisions that shape this code, intentional or not.

Which architecture decisions shape this codebase? They can be intentional or accidental.

For each decision, show:
1. Where it is visible in the code.
2. What it makes easy and what it makes hard.
3. Whether the code still follows it everywhere. Show the places that break the pattern.

## Where data lives and how it moves
> Stores, owners, readers, and the path of the most important data.

Explain the data in this system.

Which stores exist (databases, caches, queues, files, external services)? For each store, who writes to it and who reads from it?

Draw the path of the most important data as an ASCII diagram. Point out data that has two owners, and data that can become inconsistent.

## How the services connect
> Dependencies and contracts between the repositories in this workspace.

How do the repositories and services in this workspace depend on each other?

For each connection, show the caller, the callee, the contract between them (endpoint, message, schema, shared library), and the file where each side is defined.

Draw a dependency diagram in ASCII. Point out contracts where the two sides do not match.

## What happens when something fails?
> Timeouts, retries, and failures that spread.

Pick the most important external dependencies of this code (database, other services, third-party APIs).

For each one, what happens in the code when it is slow or down? Follow the timeouts, retries, fallbacks, and error handling.

Show where a failure can spread to other parts, lose data, or leave work half done.

## Tour for a new engineer
> What to read first, and in which order.

I am new to this codebase.

Give me a reading order: the 10 files to read first, and why each one matters. Then follow one typical request through the code and explain every step.

Keep it concrete. Use real file paths and line numbers.

## Where is it risky to change?
> Code with many callers, hidden coupling, or no tests.

Which parts of this code are the hardest or the riskiest to change?

Look for code with many callers, code without tests, long and complex functions, shared state, and hidden coupling between parts.

For each risky part, show the evidence, and say what we should check before we change it.
