# Chat history is trimmed to about half the context window

- Date: 2026-11-05
- Status: accepted

## Decision

The server sends the system prompt, as much recent chat history as fits in about half of the model's `context_length` (estimated at 3.5 characters per token), and the new message. The oldest messages go first. Tool calls and tool results are not stored in the chat; later turns see only the text of earlier answers. The tool loop allows 6 rounds, then asks once more without tools.

## Why

The other half is left for tool results (library passages) and the answer. A real tokenizer call to llama-server per message would cost a round trip for little gain. Storing tool rounds would bloat history and the database for a small model with an 8k window.
