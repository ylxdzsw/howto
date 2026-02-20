howto
=====

Execute natural language commands.

The binary changes its action depends on the name:

- **howto** - Interactively select a command to execute.
- **yolo** - Direct execution. Takes the top result and runs it immediately.


## Configuration

`~/.config/howto/config.json`:

```json
{
  "api_key": "sk-or-v1-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", // OpenRouter API Key
  "model": "openrouter/free", // model id to use
  "reasoning_enabled": true,
  "guardrail_enabled": true,
  "guardrail_reasoning_enabled": false
}
```

Get free API key from [openrouter.ai](https://openrouter.ai/settings).


## Usage

```bash
# Interactive mode - review before running
howto "find all js files modified in last 7 days"
howto "convert all png to jpg in current directory"

# Direct mode - just run it
yolo "restart docker daemon"
yolo "kill all node processes"
```

## Context to LLM

The tool gathers context about your environment before querying the LLM:
- Current working directory
- Available commands in $PATH
- Operating system
