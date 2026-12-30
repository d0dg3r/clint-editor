---
status: accepted
---

# MCP runs in the open window, reached by a stdio bridge

An agent should read and change the film a person already has open. Clint therefore speaks MCP as a server inside that window. The host starts a small stdio program; that program forwards messages to the window over a local socket. MCP stays off until the person turns it on. Reading is then allowed. Every change to the film needs a visible yes or no in the window. Only the same user on this machine may connect. If the window is closed or MCP is off, the agent is refused and the film stays as it was.

A second Clint without a window would fight the project lock, and the person would not see the change. Plain stdio cannot attach to a window that is already open, because the host would have to start the server as a new process. Streamable HTTP on localhost would leave hosts that only speak stdio outside.

## Considered Options

- **stdio in the open window, through a bridge** (chosen)
- **Streamable HTTP on localhost**
- **MCP only when the host starts Clint itself**
- **A second headless Clint**

## Consequences

- The window is the server. The bridge is not a second editor.
- Every agent change still goes through `Edit` and `Editor::apply`, after the person accepts it.
- The first build of this work is recording and Whisper in the app. MCP follows after that.
