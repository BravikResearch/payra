import {
	RiAddLine,
	RiCheckLine,
	RiCloseLine,
	RiDeleteBinLine,
	RiErrorWarningLine,
	RiFileCopyLine,
	RiKey2Line,
	RiRefreshLine,
	RiSparklingLine,
} from "@remixicon/react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import { Divider } from "@/components/base/divider/divider";
import { Input } from "@/components/base/input/input";
import {
	AlertDialog,
	Modal,
	ModalBody,
	ModalFooter,
	ModalHeader,
} from "@/components/base/modal/modal";
import { Skeleton } from "@/components/base/skeleton/skeleton";
import { toast } from "@/components/base/toast/toast";
import { API_BASE_URL } from "@/shared/api/client";
import {
	type ApiToken,
	buildMcpConfigSnippet,
	buildMcpEndpointUrl,
	type CreatedApiToken,
	formatLastUsedLabel,
	formatTokenDate,
	MAX_TOKEN_NAME_CHARS,
	parseTokenName,
	type RawApiToken,
	type TokenName,
} from "./api-token";
import {
	useCreateApiTokenMutation,
	useRevokeApiTokenMutation,
} from "./mutations";
import { apiTokensQueryOptions } from "./queries";

const connectAiRoute = getRouteApi("/_protected/connect-ai");
const MCP_ENDPOINT_URL = buildMcpEndpointUrl(API_BASE_URL);

/** Manages Personal Access Tokens and shows how to connect AI agents over MCP. */
export function ConnectAiPage() {
	const { sessionId } = connectAiRoute.useRouteContext();
	const [revealedToken, setRevealedToken] = useState<CreatedApiToken | null>(
		null,
	);

	if (!sessionId) {
		return null;
	}

	return (
		<section
			aria-labelledby="connect-ai-title"
			className="flex min-h-full flex-col gap-5 pt-14 pe-4 pb-6 ps-6 sm:pe-6 sm:ps-10"
		>
			<header className="mx-auto flex w-full max-w-3xl flex-col gap-3">
				<div className="flex flex-col gap-1">
					<h1 id="connect-ai-title" className="text-title-2-medium">
						Connect with AI
					</h1>
					<p className="text-body-2-regular text-text-secondary">
						Create personal API keys so Gemini, Claude, ChatGPT, or Cursor can
						check credits, read contacts, and schedule SMS through Payra's MCP
						endpoint.
					</p>
				</div>
				<Divider />
			</header>

			<div className="mx-auto flex w-full max-w-3xl flex-col gap-4">
				<ApiKeysCard
					sessionId={sessionId}
					revealedToken={revealedToken}
					onTokenCreated={setRevealedToken}
					onDismissRevealed={() => setRevealedToken(null)}
					onTokenRevoked={(revokedId) => {
						if (revealedToken?.apiToken.id === revokedId) {
							setRevealedToken(null);
						}
					}}
				/>
				<McpEndpointCard
					mcpUrl={MCP_ENDPOINT_URL}
					rawToken={revealedToken?.token}
				/>
			</div>
		</section>
	);
}

interface ApiKeysCardProps {
	readonly sessionId: string;
	readonly revealedToken: CreatedApiToken | null;
	readonly onTokenCreated: (created: CreatedApiToken) => void;
	readonly onDismissRevealed: () => void;
	readonly onTokenRevoked: (tokenId: ApiToken["id"]) => void;
}

function ApiKeysCard({
	sessionId,
	revealedToken,
	onTokenCreated,
	onDismissRevealed,
	onTokenRevoked,
}: ApiKeysCardProps) {
	const tokensQuery = useQuery(apiTokensQueryOptions(sessionId));
	const createMutation = useCreateApiTokenMutation(sessionId);
	const revokeMutation = useRevokeApiTokenMutation(sessionId);
	const [isCreateOpen, setIsCreateOpen] = useState(false);
	const [tokenToRevoke, setTokenToRevoke] = useState<ApiToken | null>(null);

	const tokenData = tokensQuery.data;
	const tokens = tokenData?.tokens ?? [];
	const atLimit =
		tokenData !== undefined && tokenData.tokens.length >= tokenData.maxTokens;

	return (
		<div className="flex flex-col gap-4 rounded-3xl border border-border-button-default bg-background-full p-5 sm:p-6">
			<div className="flex flex-wrap items-start justify-between gap-3">
				<div className="flex flex-col gap-1">
					<div className="flex items-center gap-2">
						<h2 className="text-headline-medium">API Keys</h2>
						{tokenData ? (
							<Chip color={atLimit ? "orange" : "neutral"}>
								{tokenData.tokens.length} / {tokenData.maxTokens}
							</Chip>
						) : null}
					</div>
					<p className="text-body-2-regular text-text-secondary">
						Each key grants MCP access to your Payra account until you revoke
						it.
					</p>
				</div>

				<Button
					variant="primary"
					size="small"
					leadingIcon={RiAddLine}
					disabled={tokensQuery.isPending || tokensQuery.isError || atLimit}
					onClick={() => setIsCreateOpen(true)}
				>
					Create API key
				</Button>
			</div>

			{atLimit && tokenData ? (
				<p className="rounded-xl border border-border-button-default bg-background-secondary-default px-3.5 py-2.5 text-body-2-regular text-text-secondary">
					Maximum of {tokenData.maxTokens} active keys reached. Revoke an unused
					key before creating a new one.
				</p>
			) : null}

			{revealedToken ? (
				<NewTokenBanner created={revealedToken} onDismiss={onDismissRevealed} />
			) : null}

			<Divider />

			{tokensQuery.isPending ? (
				<div className="flex flex-col gap-3">
					<Skeleton className="h-14 w-full rounded-2xl" />
					<Skeleton className="h-14 w-full rounded-2xl" />
				</div>
			) : tokensQuery.isError ? (
				<div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border-error-default bg-background-secondary-default p-4">
					<div className="flex items-center gap-2.5 text-body-2-regular text-text-error-primary">
						<RiErrorWarningLine aria-hidden className="size-5 shrink-0" />
						<span>Could not load your API keys.</span>
					</div>
					<Button
						variant="secondary"
						size="small"
						leadingIcon={RiRefreshLine}
						onClick={() => void tokensQuery.refetch()}
					>
						Retry
					</Button>
				</div>
			) : tokens.length === 0 ? (
				<div className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-border-button-default bg-background-secondary-default px-4 py-8 text-center">
					<RiKey2Line
						aria-hidden
						className="size-7 text-foreground-icon-tertiary"
					/>
					<p className="text-body-medium text-text-primary">No API keys yet</p>
					<p className="max-w-sm text-body-2-regular text-text-secondary">
						Create a key named after your AI client (for example, Claude or
						Cursor) to connect it to Payra.
					</p>
				</div>
			) : (
				<ul className="flex flex-col divide-y divide-separator-border">
					{tokens.map((item) => (
						<ApiTokenRow
							key={item.id}
							token={item}
							onRequestRevoke={() => setTokenToRevoke(item)}
						/>
					))}
				</ul>
			)}

			<CreateApiKeyModal
				isOpen={isCreateOpen}
				isPending={createMutation.isPending}
				onOpenChange={setIsCreateOpen}
				onSubmit={async (name) => {
					const created = await createMutation.mutateAsync(name);
					onTokenCreated(created);
					setIsCreateOpen(false);
					toast.success("API key created", {
						description: "Copy your new key now—it will not be shown again.",
					});
				}}
			/>

			<AlertDialog
				isOpen={tokenToRevoke !== null}
				onOpenChange={(open) => {
					if (!open) setTokenToRevoke(null);
				}}
				title="Revoke API key?"
				description={
					tokenToRevoke
						? `"${tokenToRevoke.name}" (${tokenToRevoke.tokenPrefix}…) will immediately stop working in any connected AI agent.`
						: ""
				}
				confirmLabel="Revoke key"
				pendingLabel="Revoking…"
				onConfirm={async () => {
					if (!tokenToRevoke) return;
					try {
						const revokedId = await revokeMutation.mutateAsync(
							tokenToRevoke.id,
						);
						onTokenRevoked(revokedId);
						toast.success("API key revoked");
					} catch (error) {
						toast.error("Could not revoke API key", {
							description:
								error instanceof Error ? error.message : "Please try again.",
						});
						throw error;
					}
				}}
			/>
		</div>
	);
}

interface ApiTokenRowProps {
	readonly token: ApiToken;
	readonly onRequestRevoke: () => void;
}

function ApiTokenRow({ token, onRequestRevoke }: ApiTokenRowProps) {
	return (
		<li className="flex flex-wrap items-center justify-between gap-3 py-3 first:pt-0 last:pb-0">
			<div className="flex min-w-0 flex-col gap-1">
				<div className="flex flex-wrap items-center gap-2">
					<span className="truncate text-body-medium text-text-primary">
						{token.name}
					</span>
					<code
						dir="ltr"
						className="rounded-md border border-border-button-default bg-background-secondary-default px-2 py-0.5 font-mono text-caption-1-semibold text-text-secondary"
					>
						{token.tokenPrefix}…
					</code>
				</div>
				<p className="text-body-2-regular text-text-tertiary">
					Created {formatTokenDate(token.createdAt)} ·{" "}
					{formatLastUsedLabel(token.lastUsedAt)}
				</p>
			</div>

			<Button
				variant="ghost"
				size="small"
				leadingIcon={RiDeleteBinLine}
				aria-label={`Revoke ${token.name}`}
				onClick={onRequestRevoke}
			>
				Revoke
			</Button>
		</li>
	);
}

function useCopyAction() {
	const [copied, setCopied] = useState(false);
	const timerRef = useRef<number | null>(null);

	useEffect(() => {
		return () => {
			if (timerRef.current !== null) {
				window.clearTimeout(timerRef.current);
			}
		};
	}, []);

	const copy = async (value: string, label: string) => {
		try {
			await navigator.clipboard.writeText(value);
			setCopied(true);
			toast.success(`${label} copied`);
			if (timerRef.current !== null) {
				window.clearTimeout(timerRef.current);
			}
			timerRef.current = window.setTimeout(() => setCopied(false), 1800);
		} catch {
			toast.error("Could not copy to clipboard");
		}
	};

	return { copied, copy };
}

interface NewTokenBannerProps {
	readonly created: CreatedApiToken;
	readonly onDismiss: () => void;
}

function NewTokenBanner({ created, onDismiss }: NewTokenBannerProps) {
	const { copied, copy } = useCopyAction();

	return (
		<div className="flex flex-col gap-2.5 rounded-2xl border border-border-button-hover bg-background-secondary-default p-4">
			<div className="flex items-start justify-between gap-2">
				<div className="flex flex-col gap-0.5">
					<p className="text-body-medium text-text-primary">
						Copy "{created.apiToken.name}" now
					</p>
					<p className="text-body-2-regular text-text-secondary">
						For security, this secret key is only displayed once.
					</p>
				</div>
				<Button
					variant="ghost"
					size="xs"
					iconOnly
					leadingIcon={RiCloseLine}
					aria-label="Dismiss new key"
					onClick={onDismiss}
				/>
			</div>

			<div className="flex flex-wrap items-center gap-2">
				<code
					dir="ltr"
					className="min-w-0 flex-1 overflow-x-auto rounded-xl border border-border-button-default bg-background-full px-3 py-2 font-mono text-body-2-regular text-text-primary"
				>
					{created.token}
				</code>
				<Button
					variant="secondary"
					size="small"
					leadingIcon={copied ? RiCheckLine : RiFileCopyLine}
					onClick={() => void copy(created.token, "API key")}
				>
					{copied ? "Copied" : "Copy key"}
				</Button>
			</div>
		</div>
	);
}

interface CreateApiKeyModalProps {
	readonly isOpen: boolean;
	readonly isPending: boolean;
	readonly onOpenChange: (open: boolean) => void;
	readonly onSubmit: (name: TokenName) => Promise<void>;
}

function CreateApiKeyModal({
	isOpen,
	isPending,
	onOpenChange,
	onSubmit,
}: CreateApiKeyModalProps) {
	const [rawName, setRawName] = useState("");
	const [errorMessage, setErrorMessage] = useState<string | null>(null);

	const handleOpenChange = (open: boolean) => {
		if (!open && !isPending) {
			setRawName("");
			setErrorMessage(null);
		}
		onOpenChange(open);
	};

	const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
		event.preventDefault();
		const parsed = parseTokenName(rawName);
		if (parsed._tag === "err") {
			setErrorMessage(parsed.error.message);
			return;
		}

		setErrorMessage(null);
		try {
			await onSubmit(parsed.value);
			setRawName("");
		} catch (error) {
			setErrorMessage(
				error instanceof Error
					? error.message
					: "Could not create API key right now.",
			);
		}
	};

	return (
		<Modal
			size="sm"
			isOpen={isOpen}
			onOpenChange={handleOpenChange}
			isDismissable={!isPending}
			isKeyboardDismissDisabled={isPending}
		>
			{({ close }) => (
				<form onSubmit={(event) => void handleSubmit(event)}>
					<ModalHeader
						title="Create API key"
						description="Give this key a label so you remember which AI client uses it."
						icon={RiKey2Line}
					/>
					<ModalBody>
						<Input
							autoFocus
							label="Key name"
							placeholder="e.g. Claude Desktop, Cursor, Gemini"
							maxLength={MAX_TOKEN_NAME_CHARS}
							value={rawName}
							isDisabled={isPending}
							isInvalid={errorMessage !== null}
							errorMessage={errorMessage ?? undefined}
							hint={`Up to ${MAX_TOKEN_NAME_CHARS} characters.`}
							onChange={(value) => {
								setRawName(value);
								if (errorMessage) setErrorMessage(null);
							}}
						/>
					</ModalBody>
					<ModalFooter>
						<Button
							type="button"
							variant="secondary"
							disabled={isPending}
							onClick={close}
						>
							Cancel
						</Button>
						<Button
							type="submit"
							variant="primary"
							disabled={isPending || rawName.trim().length === 0}
							aria-busy={isPending || undefined}
						>
							{isPending ? "Creating…" : "Create key"}
						</Button>
					</ModalFooter>
				</form>
			)}
		</Modal>
	);
}

interface McpEndpointCardProps {
	readonly mcpUrl: string;
	readonly rawToken?: RawApiToken;
}

function McpEndpointCard({ mcpUrl, rawToken }: McpEndpointCardProps) {
	const urlCopy = useCopyAction();
	const configCopy = useCopyAction();
	const snippet = buildMcpConfigSnippet(mcpUrl, rawToken);

	return (
		<div className="flex flex-col gap-4 rounded-3xl border border-border-button-default bg-background-secondary-default p-5 sm:p-6">
			<div className="flex items-start gap-2.5">
				<RiSparklingLine
					aria-hidden
					className="mt-0.5 size-5 shrink-0 text-foreground-icon-secondary"
				/>
				<div className="flex flex-col gap-1">
					<h2 className="text-headline-medium">MCP Server Setup</h2>
					<p className="text-body-2-regular text-text-secondary">
						Paste this Remote MCP URL and your API key into any MCP-compatible
						AI client.
					</p>
				</div>
			</div>

			<div className="flex flex-col gap-1.5">
				<span className="text-caption-1-semibold text-text-secondary">
					Server URL
				</span>
				<div className="flex flex-wrap items-center gap-2">
					<code
						dir="ltr"
						className="min-w-0 flex-1 overflow-x-auto rounded-xl border border-border-button-default bg-background-full px-3 py-2 font-mono text-body-2-regular text-text-primary"
					>
						{mcpUrl}
					</code>
					<Button
						variant="secondary"
						size="small"
						leadingIcon={urlCopy.copied ? RiCheckLine : RiFileCopyLine}
						onClick={() => void urlCopy.copy(mcpUrl, "MCP URL")}
					>
						{urlCopy.copied ? "Copied" : "Copy URL"}
					</Button>
				</div>
			</div>

			<div className="flex flex-col gap-1.5">
				<div className="flex items-center justify-between gap-2">
					<span className="text-caption-1-semibold text-text-secondary">
						Client Config (JSON)
					</span>
					<Button
						variant="ghost"
						size="xs"
						leadingIcon={configCopy.copied ? RiCheckLine : RiFileCopyLine}
						onClick={() => void configCopy.copy(snippet, "MCP config")}
					>
						{configCopy.copied ? "Copied" : "Copy JSON"}
					</Button>
				</div>
				<pre
					dir="ltr"
					className="overflow-x-auto rounded-2xl border border-border-button-default bg-background-full p-3.5 font-mono text-body-2-regular text-text-secondary"
				>
					{snippet}
				</pre>
			</div>
		</div>
	);
}
