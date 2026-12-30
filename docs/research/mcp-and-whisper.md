# MCP and Whisper: primary-source research

Date: 30 December 2026

## Scope

This note collects facts from official specifications, official documentation, first-party source repositories, and first-party license files. It does not choose a product design for Clint.

Clint context used only as a constraint, not as a finding: Clint is an MIT-licensed Rust video editor for Windows and Linux. The headless crate `crates/editor` is the only way the interface reads or changes a film. Glossary terms used here: Film, Project, Clip, Text (words on the picture), Sound (an audio recording such as music or a voice-over). The app currently has no MCP, no Whisper, no microphone recording, and no transcription. The app must not take GPL code or libraries.

The user asked, in German, to equip Clint with MCP and to attach Whisper for Vertonung (putting sound or voice onto a film). Whisper is speech-to-text. This note records that distinction from the sources.

Search snippets that still name MCP `2025-11-25` as current were ignored where they conflict with the live official versioning page.

## 1. Model Context Protocol (MCP)

### 1.1 What MCP is, and the current spec version

The official introduction says:

> MCP (Model Context Protocol) is an open-source standard for connecting AI applications to external systems. Using MCP, AI applications like Claude or ChatGPT can connect to data sources (e.g. local files, databases), tools (e.g. search engines, calculators) and workflows (e.g. specialized prompts)—enabling them to access key information and perform tasks.

Source: [https://modelcontextprotocol.io](https://modelcontextprotocol.io)

The specification overview says:

> Model Context Protocol (MCP) is an open protocol that enables seamless integration between LLM applications and external data sources and tools.

and:

> The protocol uses JSON-RPC 2.0 messages to establish communication between:
>
> - Hosts: LLM applications that initiate connections
> - Clients: Connectors within the host application
> - Servers: Services that provide context and capabilities

Source: [https://modelcontextprotocol.io/specification/2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28) and [https://modelcontextprotocol.io/specification](https://modelcontextprotocol.io/specification)

The official versioning page states:

> The current protocol version is 2026-07-28.

Source: [https://modelcontextprotocol.io/specification/versioning](https://modelcontextprotocol.io/specification/versioning)

The same page says versions use `YYYY-MM-DD`, that a revision may be Draft, Current, or Final, and that `2025-11-25` and earlier used a handshake-based protocol. The `2026-07-28` changelog lists the previous revision as `2025-11-25` and records that MCP became stateless: the `initialize` / `notifications/initialized` handshake was removed, and every request carries protocol version and client capabilities in `_meta`.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog)

The specification repository is [https://github.com/modelcontextprotocol/modelcontextprotocol](https://github.com/modelcontextprotocol/modelcontextprotocol). Its LICENSE file states that the project is moving from MIT to Apache-2.0, that new contributions are Apache-2.0, and that some earlier MIT contributions remain MIT.

Source: [https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/LICENSE](https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/LICENSE)

### 1.2 Host, client, and server

The architecture specification says:

> The Model Context Protocol (MCP) follows a client-host-server architecture where each host can run multiple client instances.

Host:

> The host process acts as the container and coordinator:
>
> - Creates and manages multiple client instances
> - Controls client connection permissions and lifecycle
> - Enforces security policies and consent requirements
> - Handles user authorization decisions
> - Coordinates AI/LLM integration
> - Manages context aggregation across clients

Clients:

> Each client is created by the host and communicates with exactly one server

Servers:

> - Expose resources, tools and prompts via MCP primitives
> - Operate independently with focused responsibilities
> - Request client input (e.g. elicitation) via `InputRequiredResult` within a reply
> - Must respect security constraints
> - Can be local processes or remote services

Source: [https://modelcontextprotocol.io/specification/2026-07-28/architecture](https://modelcontextprotocol.io/specification/2026-07-28/architecture)

The official architecture overview repeats the same roles and adds locality:

> MCP Host: The AI application that coordinates and manages one or multiple MCP clients
> MCP Client: A component that maintains a connection to an MCP server and obtains context from an MCP server for the MCP host to use
> MCP Server: A program that provides context to MCP clients

> Note that MCP server refers to the program that serves context data, regardless of where it runs. MCP servers can execute locally or remotely. For example, when Claude Desktop launches the filesystem server, the server runs locally on the same machine because it uses the STDIO transport. This is commonly referred to as a “local” MCP server. The official Sentry MCP server runs on the Sentry platform, and uses the Streamable HTTP transport. This is commonly referred to as a “remote” MCP server.

The same overview names Visual Studio Code as an MCP host.

Source: [https://modelcontextprotocol.io/docs/2026-07-28/learn/architecture](https://modelcontextprotocol.io/docs/2026-07-28/learn/architecture)

### 1.3 Transports: stdio, Streamable HTTP, and SSE

The current transport overview says protocol semantics are the same on every transport, and names two standard bindings:

> 1. stdio: newline-delimited messages over the standard streams of a client-launched subprocess.
> 2. Streamable HTTP: each message is an HTTP POST to a single MCP endpoint; replies arrive as a JSON object or a request-scoped SSE stream.

> It is also possible for clients and servers to implement custom transports.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/basic/transports](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports)

stdio, from the current binding page:

> In the stdio transport, the client launches the MCP server as a subprocess. The two ends communicate over the subprocess’s standard streams:
>
> - The server reads JSON-RPC messages from `stdin` and writes JSON-RPC messages to `stdout`.
> - Each message is a single JSON-RPC request, notification, or response.
> - Messages are delimited by newlines, and MUST NOT contain embedded newlines.

> The server MUST NOT write anything to its `stdout` that is not a valid MCP message.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio)

Streamable HTTP, from the current binding page:

> Streamable HTTP was introduced in protocol version 2025-03-26 as a replacement for the HTTP+SSE transport from protocol version 2024-11-05.

> - The server exposes a single HTTP endpoint (the MCP endpoint) that accepts POST.
> - The client sends every JSON-RPC request or notification as its own HTTP POST.
> - The server answers each request with either a single JSON object or a Server-Sent Events (SSE) stream scoped to that request, carrying request-related notifications followed by the final response.

Local HTTP security on that page:

> 1. Servers MUST validate the `Origin` header on all incoming connections to prevent DNS rebinding attacks.
> 2. When running locally, servers SHOULD bind only to localhost (127.0.0.1) rather than all network interfaces (0.0.0.0).
> 3. Servers SHOULD implement proper authentication for all connections.
>
> Without these protections, attackers could use DNS rebinding to interact with local MCP servers from remote websites.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http)

SSE is still specified, but only as a Streamable HTTP response format, not as the old standalone HTTP+SSE transport. The deprecated-features registry lists:

> HTTP+SSE transport | SEP-2596 | `2025-03-26` | Streamable HTTP | First revision released on or after 2026-09-03

and:

> The HTTP+SSE transport and the `includeContext` values were already described as deprecated before the lifecycle policy existed; SEP-2596 reclassifies them as Deprecated under its transition provisions.

> No features have been removed under this policy yet.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/deprecated](https://modelcontextprotocol.io/specification/2026-07-28/deprecated)

The previous Current revision `2025-11-25` already defined only stdio and Streamable HTTP as the two standard transports, and described HTTP+SSE as deprecated.

Source: [https://modelcontextprotocol.io/specification/2025-11-25/basic/transports](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)

### 1.4 Primitives

Current `2026-07-28` specification overview:

Servers offer:

> - Resources: Context and data, for the user or the AI model to use
> - Prompts: Templated messages and workflows for users
> - Tools: Functions for the AI model to execute

Clients may offer:

> - Elicitation: Server requests for additional information from users

Source: [https://modelcontextprotocol.io/specification/2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28)

The `2025-11-25` specification overview still listed Sampling and Roots as client features. Those two, plus Logging, are deprecated in `2026-07-28`. New implementations SHOULD NOT adopt them.

Source: [https://modelcontextprotocol.io/specification/2025-11-25/index](https://modelcontextprotocol.io/specification/2025-11-25/index) and [https://modelcontextprotocol.io/specification/2026-07-28/changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog)

#### Tools

> The Model Context Protocol (MCP) allows servers to expose tools that can be invoked by language models. Tools enable models to interact with external systems, such as querying databases, calling APIs, or performing computations.

> Tools in MCP are designed to be model-controlled, meaning that the language model can discover and invoke tools automatically based on its contextual understanding and the user’s prompts.

> For trust & safety and security, there SHOULD always be a human in the loop with the ability to deny tool invocations.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/server/tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)

#### Resources

> Resources allow servers to share data that provides context to language models, such as files, database schemas, or application-specific information. Each resource is uniquely identified by a URI.

> Resources in MCP are designed to be application-driven, with host applications determining how to incorporate context based on their needs.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/server/resources](https://modelcontextprotocol.io/specification/2026-07-28/server/resources)

#### Prompts

> Prompts allow servers to provide structured messages and instructions for interacting with language models. Clients can discover available prompts, retrieve their contents, and provide arguments to customize them.

> Prompts are designed to be user-controlled, meaning they are exposed from servers to clients with the intention of the user being able to explicitly select them for use.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/server/prompts](https://modelcontextprotocol.io/specification/2026-07-28/server/prompts)

#### Sampling (deprecated in the current spec)

> Deprecated: The Sampling feature is deprecated as of protocol version `2026-07-28` (SEP-2577). […] New implementations SHOULD NOT adopt it; existing implementations SHOULD migrate to integrating directly with LLM provider APIs.

> The Model Context Protocol (MCP) provides a standardized way for servers to request LLM sampling (“completions” or “generations”) from language models via clients. This flow allows clients to maintain control over model access, selection, and permissions while enabling servers to leverage AI capabilities—with no server API keys necessary.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/client/sampling](https://modelcontextprotocol.io/specification/2026-07-28/client/sampling)

#### Roots (deprecated in the current spec)

> Deprecated: The Roots feature is deprecated as of protocol version `2026-07-28` (SEP-2577). […] New implementations SHOULD NOT adopt it; existing implementations SHOULD migrate to passing directories or files via tool parameters, resource URIs, or server configuration.

> The Model Context Protocol (MCP) provides a standardized way for clients to expose filesystem “roots” to servers. Roots inform servers about the directories and files the client considers relevant, so that servers can focus their operations accordingly. They are informational guidance rather than an access-control mechanism. The protocol does not enforce that servers stay within roots.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/client/roots](https://modelcontextprotocol.io/specification/2026-07-28/client/roots)

#### Elicitation

> The Model Context Protocol (MCP) provides a standardized way for servers to request additional information from users through the client during interactions. This flow allows clients to maintain control over user interactions and data sharing while enabling servers to gather necessary information dynamically. Elicitation supports two modes:
>
> - Form mode: Servers can request structured data from users with JSON schemas to validate responses
> - URL mode: Servers can direct users to external URLs for sensitive interactions that must not pass through the MCP client

Source: [https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation](https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation)

### 1.5 Can a desktop GUI app be a server, a client, or both?

The specification does not restrict MCP servers or hosts to a particular UI toolkit. It defines roles:

- A host is an LLM application that initiates connections.
- A client is a connector inside the host, with a 1:1 connection to one server.
- A server provides context and capabilities, and can be a local process or a remote service.

Sources: architecture pages cited above.

Official docs give desktop examples of hosts: Claude Desktop and Visual Studio Code. They do not publish a rule that a desktop GUI cannot also implement a server. The stdio binding describes a server as a subprocess launched by the client. Streamable HTTP describes a server as an independent process that can handle multiple client connections.

A desktop editor could therefore, as a matter of protocol roles:

- act as an MCP **server**, exposing tools, resources, or prompts to some other host;
- act as an MCP **host**, creating clients that talk to other servers;
- do both, if it both exposes its own server and hosts clients.

The sources do not say that a GUI window is required or forbidden. They also do not say that MCP itself edits a film, records a microphone, or synthesizes speech.

Official local-versus-remote guidance, from the architecture overview:

> Local MCP servers that use the STDIO transport typically serve a single MCP client, whereas remote MCP servers that use the Streamable HTTP transport will typically serve many MCP clients.

Source: [https://modelcontextprotocol.io/docs/2026-07-28/learn/architecture](https://modelcontextprotocol.io/docs/2026-07-28/learn/architecture)

### 1.6 Security notes that matter for a local editor

From the specification’s Security and Trust & Safety section:

> 1. User Consent and Control
>
> - Users must explicitly consent to and understand all data access and operations
> - Users must retain control over what data is shared and what actions are taken
> - Implementors should provide clear UIs for reviewing and authorizing activities
>
> 2. Data Privacy
>
> - Hosts must obtain explicit user consent before exposing user data to servers
> - Hosts must not transmit resource data elsewhere without user consent
>
> 3. Tool Safety
>
> - Tools represent arbitrary code execution and must be treated with appropriate caution.
> - In particular, descriptions of tool behavior such as annotations should be considered untrusted, unless obtained from a trusted server.
> - Hosts must obtain explicit user consent before invoking any tool
> - Users should understand what each tool does before authorizing its use

> While MCP itself cannot enforce these security principles at the protocol level, implementors SHOULD: […]

Source: [https://modelcontextprotocol.io/specification/2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28)

From the tools page:

> If the response to a `tools/call` request is lost, the tool may already have run, and calling it again can repeat its effects.

> For trust & safety and security, clients MUST consider tool annotations to be untrusted unless they come from trusted servers.

Servers MUST validate all tool inputs, implement access controls, rate-limit tool invocations, and sanitize tool outputs. Clients SHOULD prompt for user confirmation on sensitive operations, show tool inputs to the user before calling the server, validate tool results, implement timeouts, and log tool usage.

Source: [https://modelcontextprotocol.io/specification/2026-07-28/server/tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)

From Security Best Practices, local servers:

> Local MCP servers are MCP Servers running on a user’s local machine, either by the user downloading and executing a server, authoring a server themselves, or installing through a client’s configuration flows. These servers may have direct access to the user’s system and may be accessible to other processes running on the user’s machine, making them attractive targets for attacks.

Listed risks include arbitrary code execution, data exfiltration, and data loss.

> MCP server developers intending for their servers to be run locally SHOULD implement measures to prevent unauthorized usage from malicious processes:
>
> - Use the `stdio` transport to limit access to just the MCP client
> - Restrict access if using an HTTP transport, such as:
>   - Require an authorization token
>   - Use unix domain sockets or other Interprocess Communication (IPC) mechanisms with restricted access

Source: [https://modelcontextprotocol.io/specification/2026-07-28/basic/security_best_practices](https://modelcontextprotocol.io/specification/2026-07-28/basic/security_best_practices)

Resource servers that serve `file://` URIs:

> Servers MUST sanitize file paths to prevent directory traversal attacks when serving `file://` resources

Source: [https://modelcontextprotocol.io/specification/2026-07-28/server/resources](https://modelcontextprotocol.io/specification/2026-07-28/server/resources)

### 1.7 Official Rust SDK

The official SDK table lists:

> Rust | modelcontextprotocol/rust-sdk | Tier 1

Source: [https://modelcontextprotocol.io/docs/2026-07-28/sdk](https://modelcontextprotocol.io/docs/2026-07-28/sdk)

The SDK README says:

> An official Rust Model Context Protocol SDK implementation with tokio async runtime.

> This repository contains the following crates:
>
> - rmcp: The core crate providing the RMCP protocol implementation
> - rmcp-macros: A procedural macro crate for generating RMCP tool implementations

> This SDK implements the stable MCP **`2026-07-28`** specification while remaining fully compatible with the **`2025-11-25`** release and earlier versions.

Source: [https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/README.md](https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/README.md)

Repository: [https://github.com/modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk)

Crate: `rmcp`. crates.io lists default version `3.17.1` (updated 2026-12-28) and license `Apache-2.0` on that version. The workspace `Cargo.toml` also sets `license = "Apache-2.0"`.

Sources: [https://crates.io/api/v1/crates/rmcp](https://crates.io/api/v1/crates/rmcp), [https://github.com/modelcontextprotocol/rust-sdk/blob/main/Cargo.toml](https://github.com/modelcontextprotocol/rust-sdk/blob/main/Cargo.toml)

The repository LICENSE file is the same MCP dual-license transition text as the specification repository: Apache-2.0 for new contributions, MIT remaining on unrelicensed older contributions, CC-BY-4.0 for documentation excluding specifications.

Source: [https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/LICENSE](https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/LICENSE)

The crate README lists both server and client features, and stdio plus Streamable HTTP transports.

Source: [https://github.com/modelcontextprotocol/rust-sdk/blob/HEAD/crates/rmcp/README.md](https://github.com/modelcontextprotocol/rust-sdk/blob/HEAD/crates/rmcp/README.md)

## 2. Whisper

### 2.1 What OpenAI Whisper does

The official repository README:

> Whisper is a general-purpose speech recognition model. It is trained on a large dataset of diverse audio and is also a multitasking model that can perform multilingual speech recognition, speech translation, and language identification.

> A Transformer sequence-to-sequence model is trained on various speech processing tasks, including multilingual speech recognition, speech translation, spoken language identification, and voice activity detection.

Source: [https://raw.githubusercontent.com/openai/whisper/main/README.md](https://raw.githubusercontent.com/openai/whisper/main/README.md)

The official model card:

> This is the official codebase for running the automatic speech recognition (ASR) models (Whisper models) trained and released by OpenAI.

> Sequence-to-sequence ASR (automatic speech recognition) and speech translation model

> The models are intended to transcribe and translate speech

Source: [https://raw.githubusercontent.com/openai/whisper/main/model-card.md](https://raw.githubusercontent.com/openai/whisper/main/model-card.md)

The paper abstract:

> We study the capabilities of speech processing systems trained simply to predict large amounts of transcripts of audio on the internet.

> We call our approach Whisper

> we release inference code and models at the following URL: https://github.com/openai/whisper.

Source: [https://arxiv.org/abs/2212.04356](https://arxiv.org/abs/2212.04356)

The official Python example prints `result["text"]` after `model.transcribe("audio.mp3")`. The CLI examples transcribe or translate audio files. None of the official README, model card, or paper describes generating a spoken audio file from text.

Whisper does not generate speech.

### 2.2 License of code and weights

README:

> Whisper's code and model weights are released under the MIT License. See LICENSE for further details.

Source: [https://raw.githubusercontent.com/openai/whisper/main/README.md](https://raw.githubusercontent.com/openai/whisper/main/README.md)

LICENSE:

> MIT License
>
> Copyright (c) 2022 OpenAI

Source: [https://raw.githubusercontent.com/openai/whisper/main/LICENSE](https://raw.githubusercontent.com/openai/whisper/main/LICENSE)

### 2.3 Timestamps and word-level timing

`transcribe()` returns:

> A dictionary containing the resulting text ("text") and segment-level details ("segments"), and the spoken language ("language")

Each segment is stored with `start` and `end`.

`word_timestamps`:

> Extract word-level timestamps using the cross-attention pattern and dynamic time warping, and include the timestamps for each word in each segment.

Default is `False`. The source also warns:

> Word-level timestamps on translations may not be reliable.

Source: [https://raw.githubusercontent.com/openai/whisper/main/whisper/transcribe.py](https://raw.githubusercontent.com/openai/whisper/main/whisper/transcribe.py)

Official CLI options in the same file:

> `--output_format`, `-f` […] choices=["txt", "vtt", "srt", "tsv", "json", "jsonl", "all"]
>
> `--word_timestamps` […] "(experimental) extract word-level timestamps and refine the results based on them"

`--highlight_words`, `--max_line_width`, `--max_line_count`, `--max_words_per_line`, and `--hallucination_silence_threshold` require `--word_timestamps True`.

The writers in `whisper/utils.py` emit text, WebVTT, SRT, TSV (`start`, `end`, `text` in milliseconds), JSON, or JSONL. SRT and VTT use segment times unless word timings are present.

Source: [https://raw.githubusercontent.com/openai/whisper/main/whisper/utils.py](https://raw.githubusercontent.com/openai/whisper/main/whisper/utils.py)

These outputs are text and timing. They are not a voice-over audio file.

### 2.4 Languages, including German and English

The README points to `tokenizer.py` for the language list:

> See tokenizer.py for the list of all available languages.

Source: [https://github.com/openai/whisper/blob/main/whisper/tokenizer.py](https://github.com/openai/whisper/blob/main/whisper/tokenizer.py)

That file’s `LANGUAGES` map includes:

> `"en": "english"`
>
> `"de": "german"`

and 99 language codes in total (`en` through `yue`). English-only models are named with `.en`. Multilingual models can take `--language`, for example `--language Japanese`. Translation into English uses `--task translate` on a multilingual model; the README says `turbo` is not trained for translation.

The model card says the multilingual training data covers 98 languages besides English, and that the models “show strong ASR results in ~10 languages.” It also says performance is uneven across languages.

Sources: [https://raw.githubusercontent.com/openai/whisper/main/README.md](https://raw.githubusercontent.com/openai/whisper/main/README.md), [https://raw.githubusercontent.com/openai/whisper/main/model-card.md](https://raw.githubusercontent.com/openai/whisper/main/model-card.md)

### 2.5 whisper.cpp

README:

> High-performance inference of OpenAI's Whisper automatic speech recognition (ASR) model:
>
> - Plain C/C++ implementation without dependencies
> […]
> - Support for CPU-only inference
> […]
> - C-style API

Supported platforms include:

> Linux
>
> Windows (MSVC and MinGW)

> As an example, here is a video of running the model on an iPhone 13 device - fully offline, on-device

The high-level model code is in `whisper.h` and `whisper.cpp`; the rest is the ggml library.

CLI example: build with CMake, then `./build/bin/whisper-cli -f samples/jfk.wav`. The CLI currently expects 16-bit WAV.

Sources: [https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/README.md](https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/README.md), [https://github.com/ggml-org/whisper.cpp](https://github.com/ggml-org/whisper.cpp)

License: MIT, “Copyright (c) 2023-2026 The ggml authors”.

Source: [https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/LICENSE](https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/LICENSE)

ggml itself is also MIT.

Source: [https://raw.githubusercontent.com/ggml-org/ggml/master/LICENSE](https://raw.githubusercontent.com/ggml-org/ggml/master/LICENSE)

The public C API in `include/whisper.h` exposes token start/end times `t0` and `t1`, and experimental DTW token timestamps. The CLI can write txt, VTT, SRT, JSON, and full JSON; `--output-words` is documented as “output script for generating karaoke video”; timestamps print unless `--no-timestamps` is set.

Sources: [https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/include/whisper.h](https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/include/whisper.h), [https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/examples/cli/cli.cpp](https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/examples/cli/cli.cpp)

whisper.cpp is an ASR inference engine. Its README does not describe speech synthesis.

### 2.6 faster-whisper

This is a distinct implementation, not an OpenAI first-party repository. The SYSTRAN repository README:

> **faster-whisper** is a reimplementation of OpenAI's Whisper model using CTranslate2, which is a fast inference engine for Transformer models.

> Unlike openai-whisper, FFmpeg does **not** need to be installed on the system. The audio is decoded with the Python library PyAV which bundles the FFmpeg libraries in its package.

It documents word-level timestamps:

> `segments, _ = model.transcribe("audio.mp3", word_timestamps=True)`

and prints `segment.start`, `segment.end`, and `word.start` / `word.end`.

When a model size such as `"large-v3"` is loaded, “the corresponding CTranslate2 model is automatically downloaded from the Hugging Face Hub.”

Source: [https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/README.md](https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/README.md)

License: MIT, Copyright (c) 2023 SYSTRAN. `setup.py` also declares `license="MIT"`.

Sources: [https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/LICENSE](https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/LICENSE), [https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/setup.py](https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/setup.py)

`requirements.txt` depends on:

> ctranslate2>=4.0,<5
> huggingface_hub>=0.23
> tokenizers>=0.13,<1
> onnxruntime>=1.14,<2
> av>=11
> tqdm

Source: [https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/requirements.txt](https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/requirements.txt)

CTranslate2 is MIT. PyAV’s LICENSE.txt is a BSD-style notice. PyAV bundling FFmpeg is a separate license question; this note did not audit the FFmpeg build inside PyAV wheels.

Sources: [https://raw.githubusercontent.com/OpenNMT/CTranslate2/master/LICENSE](https://raw.githubusercontent.com/OpenNMT/CTranslate2/master/LICENSE), [https://raw.githubusercontent.com/PyAV-Org/PyAV/main/LICENSE.txt](https://raw.githubusercontent.com/PyAV-Org/PyAV/main/LICENSE.txt)

faster-whisper’s README requires Python 3.9 or greater. It does not claim to be a Rust library.

### 2.7 Does Whisper produce a voice-over audio file?

No. Official Whisper transcribes or translates speech to text. Official CLI writers emit `.txt`, `.vtt`, `.srt`, `.tsv`, `.json`, and `.jsonl`. None of the cited Whisper sources describe writing a spoken audio file.

## 3. Speech synthesis (TTS), as contrast only

These systems create spoken audio from text. They are listed only to show what Whisper is not.

### 3.1 eSpeak NG

> The eSpeak NG is a compact open source software text-to-speech synthesizer for Linux, Windows, Android and other operating systems.

> Can produce speech output as a WAV file.

> eSpeak NG Text-to-Speech is released under the GPL version 3 or later license.

It is available as a command-line program and as a shared library.

Sources: [https://raw.githubusercontent.com/espeak-ng/espeak-ng/master/README.md](https://raw.githubusercontent.com/espeak-ng/espeak-ng/master/README.md), [https://raw.githubusercontent.com/espeak-ng/espeak-ng/master/COPYING](https://raw.githubusercontent.com/espeak-ng/espeak-ng/master/COPYING)

GPL-3.0-or-later is incompatible with Clint’s “no GPL in the app” rule if linked or shipped as part of the app. This note does not decide packaging.

### 3.2 Piper

The historical repository [https://github.com/rhasspy/piper](https://github.com/rhasspy/piper) now says only:

> Development has moved: https://github.com/OHF-Voice/piper1-gpl

Its old LICENSE.md is MIT, Copyright (c) 2022 Michael Hansen.

The current repository README:

> A fast and local neural text-to-speech engine that embeds espeak-ng for phonemization.

Its COPYING file is GNU GPL version 3. The licensing page says:

> The Piper **engine** is GPL-3.0-or-later.

and that voice models have their own dataset licenses, which must be read from each `MODEL_CARD`.

Sources: [https://raw.githubusercontent.com/rhasspy/piper/master/README.md](https://raw.githubusercontent.com/rhasspy/piper/master/README.md), [https://raw.githubusercontent.com/rhasspy/piper/master/LICENSE.md](https://raw.githubusercontent.com/rhasspy/piper/master/LICENSE.md), [https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/README.md](https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/README.md), [https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/COPYING](https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/COPYING), [https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/docs/LICENSING.md](https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/docs/LICENSING.md)

Current Piper is local TTS, and its engine license is GPL.

### 3.3 Coqui TTS

> 🐸TTS is a library for advanced Text-to-Speech generation.

The README shows local synthesis, including German examples such as `tts_models/de/thorsten/tacotron2-DDC` and `tts.tts_to_file(..., file_path=...)`. Installation is `pip install TTS`. The code license file is Mozilla Public License 2.0.

Sources: [https://raw.githubusercontent.com/coqui-ai/TTS/dev/README.md](https://raw.githubusercontent.com/coqui-ai/TTS/dev/README.md), [https://raw.githubusercontent.com/coqui-ai/TTS/dev/LICENSE.txt](https://raw.githubusercontent.com/coqui-ai/TTS/dev/LICENSE.txt)

The XTTS-v2 model card on Hugging Face says:

> This model is licensed under Coqui Public Model License.

That is a different license from the MPL-2.0 code license. The CPML URL cited in older Coqui pages (`https://coqui.ai/cpml`) returned 404 during this research.

Source: [https://huggingface.co/coqui/XTTS-v2](https://huggingface.co/coqui/XTTS-v2)

### 3.4 OpenAI TTS API (cloud)

Official docs:

> Learn how to turn text into lifelike spoken audio.

> For new integrations, generate speech with Realtime. For existing integrations, the Audio API `speech` endpoint supports GPT-4o mini TTS, `tts-1`, and `tts-1-hd`.

The API reference:

> POST `/audio/speech`
>
> Generates audio from the input text.
>
> Returns the audio file content, or a stream of audio events.

The documented call is to `https://api.openai.com/v1/audio/speech` with `Authorization: Bearer $OPENAI_API_KEY`. That is a cloud HTTP API. The Speech API models named there are deprecated and scheduled to shut down on 6 January 2027; new integrations are directed to the Realtime API.

Sources: [https://platform.openai.com/docs/guides/text-to-speech](https://platform.openai.com/docs/guides/text-to-speech), [https://platform.openai.com/docs/api-reference/audio/createSpeech](https://platform.openai.com/docs/api-reference/audio/createSpeech)

## 4. Fit constraints for Clint

### 4.1 GPL

openai/whisper code and weights: MIT.

whisper.cpp: MIT. ggml: MIT.

faster-whisper: MIT. CTranslate2: MIT. PyAV: BSD-style.

The official Rust MCP SDK crate `rmcp` 3.17.1: Apache-2.0, with the repository LICENSE also recording remaining MIT contributions.

None of those first-party Whisper or MCP Rust licenses is GPL. That is a license-text fact, not a legal opinion about a particular shipping combination.

TTS contrast: eSpeak NG is GPL-3.0-or-later. Current Piper is GPL-3.0-or-later and embeds espeak-ng. Those licenses conflict with “no GPL in the app” if they are linked or shipped as part of Clint. Coqui TTS code is MPL-2.0; XTTS-v2 weights are under CPML, whose full text was not retrieved.

Clint already treats FFmpeg as an LGPL library for decode and as a separate program for encode, so that GPL encoders are not linked into the MIT app. That split is recorded in ADR 0003 of this repository. It is an existing Clint constraint, not an MCP or Whisper rule.

### 4.2 Integration shapes

The sources support two shapes that already exist in the Whisper ecosystem:

1. **In-process library.** openai/whisper is a Python library (`import whisper`; `model.transcribe(...)`). whisper.cpp publishes a C-style API in `include/whisper.h`. faster-whisper is a Python library around CTranslate2.
2. **Separate program.** openai/whisper installs a `whisper` CLI. whisper.cpp builds `whisper-cli`. Both read audio and write transcripts.

Clint already uses both shapes for FFmpeg: library for decode, program for encode (ADR 0003). The Whisper sources do not require one shape.

MCP integration shapes from the spec:

- A local MCP server is typically launched as a stdio subprocess by a host.
- A remote or local HTTP server uses Streamable HTTP.

A GUI editor is not required by MCP to pick either role.

Official openai/whisper also requires the `ffmpeg` command-line tool on the system, plus Python packages including `torch` and `tiktoken`.

Sources: Whisper README and `requirements.txt`.

### 4.3 Model file sizes

The OpenAI README lists parameter counts and approximate VRAM, not disk size of the `.pt` files:

| Size | Parameters | Required VRAM |
| --- | --- | --- |
| tiny | 39 M | ~1 GB |
| base | 74 M | ~1 GB |
| small | 244 M | ~2 GB |
| medium | 769 M | ~5 GB |
| large | 1550 M | ~10 GB |
| turbo | 809 M | ~6 GB |

Source: [https://raw.githubusercontent.com/openai/whisper/main/README.md](https://raw.githubusercontent.com/openai/whisper/main/README.md)

The model card lists turbo as 798 M parameters, which disagrees with the README’s 809 M. Both pages are first-party.

Source: [https://raw.githubusercontent.com/openai/whisper/main/model-card.md](https://raw.githubusercontent.com/openai/whisper/main/model-card.md)

whisper.cpp’s models README lists ggml disk sizes:

| Model | Disk |
| --- | --- |
| tiny / tiny.en | 75 MiB |
| base / base.en | 142 MiB |
| small / small.en | 466 MiB |
| medium / medium.en | 1.5 GiB |
| large-v1 / large-v2 / large-v3 | 2.9 GiB |
| large-v3-turbo | 1.5 GiB |
| large-v3-q5_0 | 1.1 GiB |
| large-v3-turbo-q5_0 | 547 MiB |

The whisper.cpp README also lists runtime memory, for example tiny ~273 MB and large ~3.9 GB.

Sources: [https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/models/README.md](https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/models/README.md), [https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/README.md](https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/README.md)

The official OpenAI download URLs in `whisper/__init__.py` were checked with HTTP HEAD on 30 December 2026. `Content-Length` of the `.pt` files:

| File | Bytes |
| --- | --- |
| tiny.en.pt | 75,571,315 |
| tiny.pt | 75,572,083 |
| base.en.pt | 145,261,783 |
| base.pt | 145,262,807 |
| small.en.pt | 483,615,683 |
| small.pt | 483,617,219 |
| medium.en.pt | 1,528,006,491 |
| medium.pt | 1,528,008,539 |
| large-v3.pt | 3,087,371,615 |
| large-v3-turbo.pt | 1,617,941,637 |

These byte counts are measurements of the first-party download URLs, not figures printed in the OpenAI README.

## What the sources do not support

- Whisper is not Vertonung. Official Whisper, whisper.cpp, and faster-whisper convert speech to text (and, for multilingual Whisper models, speech to English text). They do not create a voice-over Sound.
- Whisper does not record from a microphone. The official examples take audio files or arrays.
- MCP is not a speech protocol. It connects AI hosts to tools, resources, and prompts. It does not transcribe, synthesize, or edit a Film by itself.
- MCP tools can have side effects. A tool that changed a Project would still have to go through Clint’s own edit path; the MCP spec does not define Clint edits.
- faster-whisper is not an OpenAI first-party project.
- Current Piper and eSpeak NG are not GPL-free TTS engines.
- OpenAI’s official TTS offering cited here is a cloud API, not an offline library.
- The sources do not say that attaching Whisper would add Texts, Sounds, or microphone recording to Clint. Those would be separate product choices.
- Word-level timestamps exist, but the official Whisper CLI labels `--word_timestamps` as experimental.

## Open factual gaps

- The Coqui Public Model License full text was not retrieved (`https://coqui.ai/cpml` returned 404). The XTTS-v2 model card still names that license.
- The OpenAI README does not state `.pt` disk sizes. The byte counts above come from HTTP HEAD of the official download URLs.
- The OpenAI README and model card disagree on turbo parameter count (809 M vs 798 M).
- This note did not audit the FFmpeg build bundled inside PyAV wheels, so faster-whisper’s full license stack is not fully closed.
- Hugging Face model cards for `openai/whisper-*` mix OpenAI text with Hugging Face text; they were not used as the license or capability source.
- Whether a shipping Clint package may download Whisper weights at runtime, and under which notice, is a packaging question the cited licenses do not answer by themselves.
- Compatibility of `rmcp` with Clint’s current Rust toolchain was not tested.
- Windows and Linux runtime behaviour of Whisper, whisper.cpp, or MCP in Clint was not tested. This is a document study.

## Source list

MCP:

- https://modelcontextprotocol.io
- https://modelcontextprotocol.io/specification
- https://modelcontextprotocol.io/specification/2026-07-28
- https://modelcontextprotocol.io/specification/versioning
- https://modelcontextprotocol.io/specification/2026-07-28/architecture
- https://modelcontextprotocol.io/specification/2026-07-28/changelog
- https://modelcontextprotocol.io/specification/2026-07-28/basic/transports
- https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio
- https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http
- https://modelcontextprotocol.io/specification/2026-07-28/server/tools
- https://modelcontextprotocol.io/specification/2026-07-28/server/resources
- https://modelcontextprotocol.io/specification/2026-07-28/server/prompts
- https://modelcontextprotocol.io/specification/2026-07-28/client/sampling
- https://modelcontextprotocol.io/specification/2026-07-28/client/roots
- https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation
- https://modelcontextprotocol.io/specification/2026-07-28/basic/security_best_practices
- https://modelcontextprotocol.io/specification/2026-07-28/deprecated
- https://modelcontextprotocol.io/specification/2025-11-25/index
- https://modelcontextprotocol.io/specification/2025-11-25/basic/transports
- https://modelcontextprotocol.io/docs/2026-07-28/learn/architecture
- https://modelcontextprotocol.io/docs/2026-07-28/sdk
- https://github.com/modelcontextprotocol/modelcontextprotocol
- https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/LICENSE
- https://github.com/modelcontextprotocol/rust-sdk
- https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/README.md
- https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/LICENSE
- https://github.com/modelcontextprotocol/rust-sdk/blob/main/Cargo.toml
- https://github.com/modelcontextprotocol/rust-sdk/blob/HEAD/crates/rmcp/README.md
- https://crates.io/api/v1/crates/rmcp

Whisper:

- https://github.com/openai/whisper
- https://raw.githubusercontent.com/openai/whisper/main/README.md
- https://raw.githubusercontent.com/openai/whisper/main/LICENSE
- https://raw.githubusercontent.com/openai/whisper/main/model-card.md
- https://raw.githubusercontent.com/openai/whisper/main/whisper/transcribe.py
- https://raw.githubusercontent.com/openai/whisper/main/whisper/utils.py
- https://raw.githubusercontent.com/openai/whisper/main/whisper/tokenizer.py
- https://raw.githubusercontent.com/openai/whisper/main/whisper/__init__.py
- https://raw.githubusercontent.com/openai/whisper/main/requirements.txt
- https://arxiv.org/abs/2212.04356
- Official weight URLs listed in `whisper/__init__.py` on `openaipublic.azureedge.net`

whisper.cpp:

- https://github.com/ggml-org/whisper.cpp
- https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/README.md
- https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/LICENSE
- https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/models/README.md
- https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/include/whisper.h
- https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/examples/cli/cli.cpp
- https://raw.githubusercontent.com/ggml-org/ggml/master/LICENSE

faster-whisper:

- https://github.com/SYSTRAN/faster-whisper
- https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/README.md
- https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/LICENSE
- https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/setup.py
- https://raw.githubusercontent.com/SYSTRAN/faster-whisper/master/requirements.txt
- https://raw.githubusercontent.com/OpenNMT/CTranslate2/master/LICENSE
- https://raw.githubusercontent.com/PyAV-Org/PyAV/main/LICENSE.txt

TTS contrast:

- https://raw.githubusercontent.com/espeak-ng/espeak-ng/master/README.md
- https://raw.githubusercontent.com/espeak-ng/espeak-ng/master/COPYING
- https://github.com/rhasspy/piper
- https://raw.githubusercontent.com/rhasspy/piper/master/README.md
- https://raw.githubusercontent.com/rhasspy/piper/master/LICENSE.md
- https://github.com/OHF-Voice/piper1-gpl
- https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/README.md
- https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/COPYING
- https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/main/docs/LICENSING.md
- https://github.com/coqui-ai/TTS
- https://raw.githubusercontent.com/coqui-ai/TTS/dev/README.md
- https://raw.githubusercontent.com/coqui-ai/TTS/dev/LICENSE.txt
- https://huggingface.co/coqui/XTTS-v2
- https://platform.openai.com/docs/guides/text-to-speech
- https://platform.openai.com/docs/api-reference/audio/createSpeech

Clint constraint already in this tree:

- `docs/adr/0003-ffmpeg-library-and-program.md`
- `GLOSSARY.md`
