# Define workflow and step inputs and outputs with JSON Schema

Workflows and steps use JSON Schema to declare their inputs and outputs so editors can generate forms, suggest fields, and flag incompatible connections. The coordinator validates inputs before execution and outputs before downstream steps or branch conditions consume them. An invalid result follows retry or failure handling, keeping a malformed review response distinct from a valid request for changes.
