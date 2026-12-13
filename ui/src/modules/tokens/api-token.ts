declare const apiTokenIdBrand: unique symbol;
declare const tokenNameBrand: unique symbol;
declare const rawApiTokenBrand: unique symbol;

/** Branded identifier for a persisted Payra API token. */
export type ApiTokenId = string & { readonly [apiTokenIdBrand]: "ApiTokenId" };

/** Branded, trimmed label for an API token (1 to 60 printable characters). */
export type TokenName = string & { readonly [tokenNameBrand]: "TokenName" };

/** Branded plaintext API token returned once at creation time. */
export type RawApiToken = string & {
	readonly [rawApiTokenBrand]: "RawApiToken";
};

/** Discriminated result value for expected parsing failures. */
export type ParseResult<T, E extends Error> =
	| { readonly _tag: "ok"; readonly value: T }
	| { readonly _tag: "err"; readonly error: E };

/** Raised when a user-supplied API key name fails domain constraints. */
export class InvalidTokenNameError extends Error {
	readonly _tag = "InvalidTokenNameError" as const;

	constructor(
		readonly reason: "empty" | "too_long" | "control_chars",
		message: string,
	) {
		super(message);
		this.name = "InvalidTokenNameError";
	}
}

/** Raised when the server returns an unexpected API token payload shape. */
export class InvalidApiTokenPayloadError extends Error {
	readonly _tag = "InvalidApiTokenPayloadError" as const;

	constructor(message: string) {
		super(message);
		this.name = "InvalidApiTokenPayloadError";
	}
}

/** Metadata for one active API token owned by the signed-in account. */
export interface ApiToken {
	readonly id: ApiTokenId;
	readonly name: TokenName;
	readonly tokenPrefix: string;
	readonly lastUsedAt: string | null;
	readonly createdAt: string;
}

/** Active token list and per-account cap returned by `GET /api/tokens`. */
export interface ApiTokenList {
	readonly tokens: readonly ApiToken[];
	readonly maxTokens: number;
}

/** One-time plaintext token paired with its saved metadata from `POST /api/tokens`. */
export interface CreatedApiToken {
	readonly token: RawApiToken;
	readonly apiToken: ApiToken;
}

/** Server route path for managing Personal Access Tokens. */
export const API_TOKENS_PATH = "/api/tokens";

/** Maximum length allowed for a token label. */
export const MAX_TOKEN_NAME_CHARS = 60;

/**
 * Parse and normalize a user-entered API key label.
 *
 * @param input - Raw string from the form field.
 * @returns Parsed `TokenName` or an `InvalidTokenNameError`.
 */
export function parseTokenName(
	input: string,
): ParseResult<TokenName, InvalidTokenNameError> {
	const trimmed = input.trim();
	if (trimmed.length === 0) {
		return {
			_tag: "err",
			error: new InvalidTokenNameError(
				"empty",
				"Enter a name for this API key.",
			),
		};
	}

	if ([...trimmed].length > MAX_TOKEN_NAME_CHARS) {
		return {
			_tag: "err",
			error: new InvalidTokenNameError(
				"too_long",
				`Name must be ${MAX_TOKEN_NAME_CHARS} characters or fewer.`,
			),
		};
	}

	for (const char of trimmed) {
		const code = char.codePointAt(0);
		if (code !== undefined && (code < 0x20 || code === 0x7f)) {
			return {
				_tag: "err",
				error: new InvalidTokenNameError(
					"control_chars",
					"Name cannot contain control characters.",
				),
			};
		}
	}

	// SAFETY: `trimmed` has been verified non-empty, <= 60 code points, and free of control chars.
	return { _tag: "ok", value: trimmed as TokenName };
}

/**
 * Parse the response body of `GET /api/tokens` into an `ApiTokenList`.
 *
 * @param payload - Untrusted JSON response from the API.
 * @returns Parsed token list and cap, or `InvalidApiTokenPayloadError`.
 */
export function parseApiTokenList(
	payload: unknown,
): ParseResult<ApiTokenList, InvalidApiTokenPayloadError> {
	if (!isRecord(payload) || !Array.isArray(payload.tokens)) {
		return invalidPayload("Invalid API token list response.");
	}
	if (
		typeof payload.max_tokens !== "number" ||
		!Number.isSafeInteger(payload.max_tokens) ||
		payload.max_tokens <= 0
	) {
		return invalidPayload("Invalid max_tokens value in token list response.");
	}

	const tokens: ApiToken[] = [];
	for (const entry of payload.tokens) {
		const parsed = parseApiToken(entry);
		if (parsed._tag === "err") {
			return parsed;
		}
		tokens.push(parsed.value);
	}

	return {
		_tag: "ok",
		value: { tokens, maxTokens: payload.max_tokens },
	};
}

/**
 * Parse the response body of `POST /api/tokens` into a `CreatedApiToken`.
 *
 * @param payload - Untrusted JSON response from the API.
 * @returns Parsed raw token and saved metadata, or `InvalidApiTokenPayloadError`.
 */
export function parseCreatedApiToken(
	payload: unknown,
): ParseResult<CreatedApiToken, InvalidApiTokenPayloadError> {
	if (
		!isRecord(payload) ||
		typeof payload.token !== "string" ||
		!payload.token.startsWith("payra_")
	) {
		return invalidPayload("Invalid created API token response.");
	}

	const parsedMeta = parseApiToken(payload.api_token);
	if (parsedMeta._tag === "err") {
		return parsedMeta;
	}

	// SAFETY: Verified non-empty string with the required `payra_` prefix from the server boundary.
	return {
		_tag: "ok",
		value: {
			token: payload.token as RawApiToken,
			apiToken: parsedMeta.value,
		},
	};
}

/**
 * Build the public Remote MCP endpoint URL from `VITE_API_URL`.
 *
 * @param apiBaseUrl - Configured Payra API origin.
 * @returns Full `/mcp` endpoint URL.
 */
export function buildMcpEndpointUrl(apiBaseUrl: string): string {
	return `${apiBaseUrl.replace(/\/+$/, "")}/mcp`;
}

/**
 * Build a copy-ready JSON configuration snippet for MCP clients.
 *
 * @param mcpUrl - Full Payra `/mcp` endpoint URL.
 * @param rawToken - Optional newly created token to prefill; falls back to a placeholder.
 * @returns Pretty-printed JSON string.
 */
export function buildMcpConfigSnippet(
	mcpUrl: string,
	rawToken?: RawApiToken,
): string {
	const bearerValue = rawToken ?? "YOUR_PAYRA_API_KEY";
	return JSON.stringify(
		{
			mcpServers: {
				payra: {
					url: mcpUrl,
					headers: {
						Authorization: `Bearer ${bearerValue}`,
					},
				},
			},
		},
		null,
		2,
	);
}

const tokenDateFormatter = new Intl.DateTimeFormat(undefined, {
	dateStyle: "medium",
});

const lastUsedFormatter = new Intl.DateTimeFormat(undefined, {
	dateStyle: "medium",
	timeStyle: "short",
});

/**
 * Format an ISO timestamp into a short readable date for token metadata rows.
 *
 * @param iso - RFC 3339 timestamp string.
 * @returns Formatted local date string.
 */
export function formatTokenDate(iso: string): string {
	const parsed = new Date(iso);
	if (Number.isNaN(parsed.getTime())) {
		return iso;
	}
	return tokenDateFormatter.format(parsed);
}

/**
 * Format a token's `lastUsedAt` timestamp for display.
 *
 * @param lastUsedAt - Nullable RFC 3339 timestamp string.
 * @returns Human-readable usage summary.
 */
export function formatLastUsedLabel(lastUsedAt: string | null): string {
	if (lastUsedAt === null) {
		return "Never used";
	}
	const parsed = new Date(lastUsedAt);
	if (Number.isNaN(parsed.getTime())) {
		return "Used recently";
	}
	return `Last used ${lastUsedFormatter.format(parsed)}`;
}

function isApiTokenId(value: unknown): value is ApiTokenId {
	return (
		typeof value === "string" &&
		/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(value)
	);
}

function parseApiToken(
	entry: unknown,
): ParseResult<ApiToken, InvalidApiTokenPayloadError> {
	if (
		!isRecord(entry) ||
		!isApiTokenId(entry.id) ||
		typeof entry.name !== "string" ||
		typeof entry.token_prefix !== "string" ||
		entry.token_prefix.length === 0 ||
		typeof entry.created_at !== "string" ||
		!Number.isFinite(Date.parse(entry.created_at)) ||
		!(
			entry.last_used_at === null ||
			(typeof entry.last_used_at === "string" &&
				Number.isFinite(Date.parse(entry.last_used_at)))
		)
	) {
		return invalidPayload("Invalid API token record.");
	}

	const parsedName = parseTokenName(entry.name);
	if (parsedName._tag === "err") {
		return invalidPayload("Invalid token name in API token record.");
	}

	return {
		_tag: "ok",
		value: {
			id: entry.id,
			name: parsedName.value,
			tokenPrefix: entry.token_prefix,
			lastUsedAt: entry.last_used_at,
			createdAt: entry.created_at,
		},
	};
}

function isRecord(value: unknown): value is Record<string, unknown> {
	return typeof value === "object" && value !== null;
}

function invalidPayload(
	message: string,
): ParseResult<never, InvalidApiTokenPayloadError> {
	return {
		_tag: "err",
		error: new InvalidApiTokenPayloadError(message),
	};
}
