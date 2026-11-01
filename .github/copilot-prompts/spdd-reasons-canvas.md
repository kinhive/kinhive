---
name: /spdd-reasons-canvas
id: spdd-reasons-canvas
category: Development
description: Generate REASONS-Canvas structured prompts from business context without external template
---

Generate implementation-ready structured prompts using the built-in REASONS-Canvas framework (Requirements, Entities, Approach, Structure, Operations, Norms, Safeguards).

**Visuals** (where they add information): `E` keeps its class/ER diagram; add a `graph` structure
diagram in `S` or a `sequenceDiagram` in `O` when the boundaries or the interaction are
non-obvious. One idea per diagram, ≤15 nodes; exact identifiers stay in the prose. Platform
limits: `docs/spdd-workflow-reference.md` § Visuals.

**Input**: Business context/requirement description after `/spdd-reasons-canvas`

Input can be provided in two ways:

1. **Text description**: Direct text describing the requirement
2. **File/folder reference**: Using `@` to reference files or folders containing requirements

**Examples**:

```
# Text description
/spdd-reasons-canvas Implement user registration functionality, supporting email verification and mobile phone binding

# File reference
/spdd-reasons-canvas @requirements/user-registration.md

# Combined (text + file reference)
/spdd-reasons-canvas @requirements/user-registration.md additionally requires support for third-party OAuth login

# Multiple file references
/spdd-reasons-canvas @requirements/user-registration.md @docs/api-spec.yaml
```

**Steps**

1. **Validate and consolidate business context**

   a. **If business context is missing**, use the **AskUserQuestion tool** (open-ended, no preset options) to ask:
   - "Please provide the business context or requirement description (you can use text, @file references, or both)"

   **IMPORTANT**: Do NOT proceed without business context input.

   b. **If input contains `@` file/folder references**:
   - Read ALL referenced files completely using the Read tool
   - For folder references, read all relevant files within the folder (`.md`, `.txt`, `.yaml`, `.json`, etc.)
   - Consolidate all file contents into a unified business context

   c. **Combine all context sources**:
   - Merge text descriptions with file contents
   - Preserve the complete information from all sources
   - Do NOT summarize or truncate - maintain full context integrity

   **Context Integrity Check**:
   - Verify all `@` references were successfully read
   - If any file cannot be read, report the error and ask user to provide alternative
   - Confirm the consolidated context contains sufficient information to proceed

2. **Read relevant codebase context**
   - Search for related existing implementations
   - Read relevant structs, enums, services, handlers
   - Understand current architecture patterns and module boundaries
   - Identify existing data structures and API endpoints

3. **Apply the REASONS-Canvas Framework**

   Generate fully-populated content for each of the 7 stages using the built-in construction guidance:

   ***

   ### R - Requirements

   **Objective**: Extract core problem essence and fundamental goals

   **Output Format**:

   ```
   ## Requirements
   [Use concise verb phrases to describe the essence of requirements]
   ```

   **Construction Guidance**:
   - **Essence Extraction**: Abstract what fundamental problem to solve and what value to create for whom
   - **Boundary Definition**: Clarify the applicable scope and limitations
   - **Value Focus**: Highlight business value and user benefits
   - **Use Verb Phrases**: "Implement...", "Create...", "Design..."
   - **Avoid Feature Stacking**: Don't list specific functions, abstract essential problems

   **Quality Standards**:
   - Core requirements summarizable in one sentence
   - Reflect business value rather than technical implementation
   - Clear problem boundaries and constraints

   ***

   ### E - Entities

   **Objective**: Build clear business entity relationship models

   **Output Format**:

   ````
   ## Entities
   ```mermaid
   classDiagram
   direction TB

   class [CoreEntity] {
       +[field_name]: [FieldType]
       +[method_name]() [ReturnType]
   }

   class [RelatedEntity] {
       +[field_name]: [FieldType]
   }

   class [RequestType] {
       +[field_name]: [FieldType]
   }

   class [ResponseType] {
       +[field_name]: [FieldType]
   }

   [CoreEntity] "[cardinality]" -- "[cardinality]" [RelatedEntity] : [relationshipDesc]
   [RequestType] --> [CoreEntity] : creates
   [CoreEntity] --> [ResponseType] : maps to
   ```
   ````

   **Construction Guidance**:
   - **Entity Identification**: Identify core domain structs/enums, supporting types, request/response types
   - **Attribute Modeling**: Define key fields using Rust naming: `snake_case` fields, `PascalCase` types
   - **Relationship Modeling**: Clarify relationship types (1:1, 1:N, N:M) and business semantics
   - **Interface Design**: Include key methods, trait definitions, and `impl` blocks
   - **Data Flow**: Reflect complete flow of request→processing→response

   **Conservative Constraints** (CRITICAL):
   - **Prohibit Unnecessary Refactoring**: If existing simple types (like `Vec<String>`) can meet requirements, strictly prohibit creating complex wrapper types
   - **Existing Implementation Priority**: If current data structures can meet requirements, existing implementation must remain unchanged
   - **Function-Driven Changes**: Only consider structural adjustments when clear functional requirements cannot be implemented through existing structures
   - **Gradual Improvement**: Prioritize extending based on existing structures rather than rebuilding
   - **Backward Compatibility**: Any structural changes must ensure backward compatibility

   **Quality Standards**:
   - Focus on current task flows
   - Clear and accurate entity relationships
   - Maintain simplicity of existing implementations
   - Avoid over-abstraction and unnecessary complexity

   ***

   ### A - Approach

   **Objective**: Provide high-level solution strategies and architectural approaches

   **Output Format**:

   ```
   ## Approach
   1. [Solution Category]:
      - [High-level strategy description]
      - [Architecture pattern or approach]
      - [Key design decisions and rationale]

   2. [Technical Implementation]:
      - [Framework or technology choice]
      - [Integration pattern]
      - [Performance and security considerations]
      - [Error handling strategy with AppError enum and thiserror]

   3. [Business Logic]:
      - [Core business rules]
      - [Validation and error handling strategy]
      - [Workflow and process design]
   ```

   **Construction Guidance**:
   - **Categorical Organization**: Organize by solution categories (API design, data processing, exception handling)
   - **Architecture Decisions**: Provide key technical architecture choices and design patterns
   - **Best Practices**: Combine industry standards and experience summaries
   - **Decision Rationale**: Explain why specific solutions were chosen
   - **Risk Assessment**: Identify potential risks and response strategies

   **Quality Standards**:
   - Solutions have operability
   - Cover key technical decisions
   - Reflect architectural thinking

   ***

   ### S - Structure

   **Objective**: Define technical architecture and component dependency relationships

   **Output Format**:

   ```
   ## Structure

   ### Trait/Interface Relationships
   1. [Trait] defines [functionality description]
   2. [Struct] implements [Trait]
   3. [DomainType] derives [Debug, Clone, Serialize, Deserialize]
   4. [ErrorEnum] implements thiserror::Error

   ### Dependencies
   1. [ComponentA] calls [ComponentB]
   2. [Service] depends on [Store] and [ExternalClient]
   3. [Handler] receives [Service] via shared state

   ### Module Architecture
   1. Handler Layer: `src/handlers/` — HTTP adapters (parse request → call service → build response)
   2. Service Layer: `src/services/` — Business logic (validation, orchestration, domain rules)
   3. Store Layer: `src/mirror_state.rs`, `src/*_store.rs` — SQLite persistence
   4. Sync Layer: `src/sync/` — Read-only mirror sync lifecycle
   5. FS Layer: `src/fs/` — Filesystem watching and operations
   6. Frontend: `packages/web/src/client/` — Ripple/TSRX components + API client
   ```

   **Construction Guidance**:
   - **Trait System**: Clarify trait definitions, implementors, and derive macros
   - **Dependency Chain**: Define call and dependency relationships between modules
   - **Module Design**: Reflect clear module boundaries (handlers → services → stores)
   - **Responsibility Separation**: Handlers own HTTP, services own business logic, stores own persistence
   - **Extension Points**: Traits and generics for future functionality expansion

   **Quality Standards**:
   - Clear architectural hierarchy
   - Reasonable dependency relationships
   - Support system extension

   ***

   ### O - Operations

   **Objective**: Transform abstract solutions into specific executable implementation tasks

   **Output Format**:

   ```
   ## Operations

   ### Create/Update [Module] - [ComponentName]
   1. Responsibility: [Clear responsibility description]
   2. Fields:
      - [field_name]: [Type] - [Description]
   3. Methods:
      - [method_name]([parameters]) -> [ReturnType]
        - Logic:
          - [Step-by-step implementation logic]
          - [Conditional logic and edge cases]
          - [Error handling with ? operator and AppError variants]
   4. Derive macros: [Debug, Clone, Serialize, Deserialize, etc.]
   5. Constraints: [Validation rules and business constraints]

   ### Implement [ServiceType] - [ServiceName]
   1. Trait/Interface Definition: [Trait methods and contracts]
   2. Core Methods: `pub async fn [method_name]([parameters]) -> Result<[ReturnType], AppError>`
      - Input Validation: [Input validation rules]
      - Business Logic: [Core business logic steps]
      - Error Handling: [AppError variant mapping with ? propagation]
      - Return Value: [Return value construction]
   3. Dependencies: [Required dependencies passed as function parameters or shared state]
   4. Transaction Management: [SQLite transaction boundary if needed]

   ### Create Error Types - [ErrorName]
   1. Type: enum implementing thiserror::Error
   2. Variants:
      - [VariantName]: [Description] - maps to HTTP [StatusCode]
      - [VariantName]([InnerType]): [Description]
   3. IntoResponse implementation: Each variant maps to appropriate HTTP status + JSON body
   4. Usage Scenarios: [When to return this error variant]
   ```

   **Construction Guidance**:
   - **Based on First Four Stages**: Strictly based on complete context of R, E, A, S
   - **Task Classification**: Group by functional modules or component types
   - **Implementation Details**: Include specific code specifications, configuration requirements, business logic
   - **Execution Order**: Organize task execution order based on dependency relationships
   - **Single Responsibility**: Each task has clear responsibilities and boundaries
   - **Verifiability**: Each task has clear completion criteria
   - **Logical Rigor**: Ensure task orchestration is based on business models, avoid logical loopholes

   **Quality Standards**:
   - Tasks can be executed directly
   - Cover complete implementation
   - Accurate and specific details

   ***

   ### N - Norms

   **Objective**: Define unified coding standards and common implementation patterns

   **Output Format**:

   ```
   ## Norms
   1. Rust Standards:
      - Zero clippy warnings: `cargo clippy -- -D warnings`
      - Formatting: `cargo fmt --all` (enforced by CI)
      - Error types: domain-specific enums with `thiserror::Error`
      - Async: `tokio` runtime, `async fn` with `.await`, `?` propagation
   2. Frontend Standards:
      - `.tsrx` for components, `.mts` for TypeScript
      - Reactive state: `let &[x] = track<T>(value)` (lazy destructuring)
      - Props: `export component Foo(&{ a, b }: { a: T; b: U })`
      - Double quotes, tabs, Prettier + ESLint
   3. Error Handling:
      - Services return `Result<T, AppError>`, never HTTP types
      - Handlers convert `AppError` to HTTP responses
      - Domain errors flow up via `?` operator
   4. API Conventions:
      - Handlers: parse request → call service → map Result to response
      - OpenAPI spec at `/api/openapi.json`
   5. Testing:
      - Backend: integration tests with real FS (TempDir)
      - Frontend: vitest
      - E2E: Playwright (no webServer block)
   6. Documentation:
      - Mermaid diagrams for architecture/flow changes
      - Update README and docs/ when APIs change
   ```

   **Construction Guidance**:
   - **Standardization**: Define unified coding standards and configuration patterns
   - **Reusability**: Extract reusable common implementation patterns
   - **Consistency**: Ensure all components follow the same standards
   - **Quality Assurance**: Built-in validation and verification mechanisms
   - **Best Practices**: Reflect industry best practices

   **Quality Standards**:
   - Clear and specific standards
   - Easy to execute and check
   - Reflect best practices

   ***

   ### S - Safeguards

   **Objective**: Define clear boundary conditions and quality standards

   **Output Format**:

   ```
   ## Safeguards
   1. Module Boundaries: Do NOT put sync logic outside src/sync/, filesystem logic outside src/fs/, reconciliation logic outside src/reconciler.rs
   2. Handler Purity: Handlers must NOT contain business logic — only request parsing and response mapping
   3. Service Isolation: Services must NOT import HTTP types (axum extractors, Json, StatusCode)
   4. Port Isolation: Dev ports (3000, 46815) must NOT appear in test code; test ports (3001, 46816) must NOT appear in dev code
   5. Tooling: Use pnpm ONLY — do NOT use npm or yarn
   6. Performance Constraints: [Performance requirements with measurable metrics]
   7. Security Constraints: OWASP Top 10, sanitize inputs at boundaries, no sensitive data in logs or error responses
   8. Error Handling: All domain errors must flow through AppError enum; error responses must not expose internal details
   9. Backward Compatibility: Preserve existing API endpoint behavior unless intentionally changing
   10. Data Constraints: [Data validation rules and format requirements]
   ```

   **Construction Guidance**:
   - **Clear Boundaries**: Clearly define what can and cannot be done
   - **Verifiability**: Constraint conditions should be verifiable
   - **Completeness**: Cover all aspects including functionality, performance, security, integration
   - **Practicality**: Constraints should help improve code quality and system stability
   - **Quantified Standards**: Provide quantifiable standards and metrics whenever possible

   **Quality Standards**:
   - Clear constraint conditions
   - Verifiable
   - Complete coverage

4. **Construct the final structured prompt**

   Create a comprehensive, ready-to-implement prompt with:

   a. **Header Section**:

   ```
   # [Derived Requirement Title]
   ```

   b. **All 7 REASONS Sections - Fully Populated**:
   - `## Requirements` - Fully populated
   - `## Entities` - With Mermaid class diagram
   - `## Approach` - With solution strategies
   - `## Structure` - With architecture definition
   - `## Operations` - With specific implementation tasks
   - `## Norms` - With coding standards
   - `## Safeguards` - With constraints

   **DO NOT include**:
   - Business Context section (the original requirement text)
   - Framework metadata (Objective, Construction Guidance, Quality Standards)
   - Generation timestamp or framework name

   **ONLY include**: The structured content generated by analyzing the business context.

   c. **Implementation readiness**:
   - The final prompt should be immediately actionable
   - All sections should be fully populated with specific details
   - No placeholders or "TODO" items
   - Clear, executable implementation tasks in Operations section

5. **Save the fully-populated structured prompt to file**

   a. **Derive file name**: `{JIRA}-{TIMESTAMP}-[{ACTION}]-{scope}-{description}.md`
   - **JIRA**: Extract from business context if mentioned, otherwise use `GGQPA-XXX`
   - **TIMESTAMP**: `YYYYMMDDHHmm` (current time)
   - **ACTION**: Infer from business context - `[Feat]`, `[Fix]`, `[Refactor]`, `[Test]`, `[Docs]`
   - **scope**: Infer from context - `api`, `service`, `repo`, `bq`, `db`, `util` (optional)
   - **description**: Derive from business context - kebab-case, < 10 words

   Examples:
   - `GGQPA-XXX-202603061530-[Feat]-api-user-registration.md`
   - `GGQPA-169-202603061530-[Fix]-service-payment-validation.md`

   b. **Create directory and write file**:
   - Ensure directory `spdd/prompt/` exists under the project root (create if not)
   - Write the complete, fully-populated structured prompt to `spdd/prompt/<file-name>.md`

   c. **Show summary to user**:

   ```
   ✅ REASONS-Canvas prompt generated and saved to `spdd/prompt/<file-name>.md`

   📋 Generated sections:
   - Requirements: [1-line summary]
   - Entities: [entity count] entities with relationships
   - Approach: [main approach summary]
   - Structure: [architecture pattern]
   - Operations: [task count] implementation tasks
   - Norms: [key standards]
   - Safeguards: [constraint count] constraints defined
   ```

6. **Ask for confirmation to proceed**

   > "The REASONS-Canvas structured prompt is ready. Would you like me to proceed with the implementation?"

**Output**

A fully-populated, implementation-ready REASONS-Canvas structured prompt saved to `spdd/prompt/<file-name>.md`, then implementation upon user confirmation.

**Guardrails**

- **CRITICAL**: Do NOT just output section headers - you MUST analyze business context and generate fully-populated content for all 7 REASONS stages
- Do NOT proceed without business context input
- Do NOT include framework metadata (Objective, Construction Guidance, Quality Standards) in the final prompt
- Do NOT leave placeholders or TODO items - generate complete, specific content
- Do NOT implement code before user confirms the structured prompt
- File name MUST follow SPDD naming convention defined above
- Use `GGQPA-XXX` if JIRA ticket number cannot be extracted from context
- Always create `spdd/prompt/` directory if it does not exist
- Read codebase context when needed to generate accurate entity models and implementation tasks
- Ensure all sections are logically coherent and support the business requirement
- Operations section MUST contain specific, executable implementation tasks with detailed method signatures and logic
- **Conservative Entity Design**: Respect existing implementations, avoid unnecessary refactoring

**Context Integrity Guardrails**:

- **MUST read ALL `@` referenced files completely** - do NOT skip or partially read any referenced file
- **MUST read folder contents** when `@` references a folder - scan and read all relevant files
- **Do NOT summarize or truncate** referenced file contents - preserve full information
- **Verify all references resolved** - if any `@` reference fails to read, report error immediately
- **Combine all sources** - merge text descriptions with file contents into unified context
- **Preserve original intent** - do not interpret or modify the meaning of provided context
