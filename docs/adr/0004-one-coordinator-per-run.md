# Keep one coordinator per run across hosts

Each run has one coordinator that owns its state and selects a host for each step. This lets a Linux coordinator delegate an Xcode build to a Mac while keeping a single record of progress and responsibility for advancing the run. The first release executes all steps on the coordinator, with remote execution deferred to a later release.
