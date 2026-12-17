# Run commands and scripts as workflow steps

Command steps execute builds, tests, and deployment scripts directly so routine work can proceed without an agent session. Authors configure the working directory, environment variables, and timeout. The host enforces the step's [execution profile and credential restrictions](0014-step-execution-profiles.md).

Each command step captures standard output, standard error, and the exit code for use in subsequent steps and conditions. For example, a test failure can route diagnostics to a fix agent. A deployment that times out follows the [recovery rules for uncertain outcomes](0018-step-failure-recovery.md).
