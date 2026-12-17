# Store workflow definitions in JSON

The canonical workflow file uses the `.workflow.json` extension. JSON gives the visual editor and MCP tools predictable parsing and serialization, and a shared schema supports validation and editor completion. Consistent formatting keeps Git diffs readable, though multiline prompts are less convenient to write inline than in YAML.

Agent steps can store a prompt inline or reference a Markdown file. The visual editor and MCP tools support creating and editing both forms. Editing a shared Markdown file updates the prompt for every workflow that references it.
