import { useMutation, useQueryClient } from "@tanstack/react-query";
import { isAxiosError } from "axios";
import {
	AuthenticationRequiredError,
	SessionRecoveredError,
} from "@/modules/auth/refresh";
import { authenticatedRequest, readApiErrorCode } from "@/shared/api/request";
import {
	API_TOKENS_PATH,
	type ApiTokenId,
	type CreatedApiToken,
	parseCreatedApiToken,
	type TokenName,
} from "./api-token";
import { apiTokensQueryOptions } from "./queries";

/** Typed failure surfaced by API key create/revoke mutations. */
export class ApiTokenActionError extends Error {
	readonly _tag = "ApiTokenActionError" as const;

	constructor(
		readonly code: "limit_reached" | "invalid_name" | "unavailable",
		message: string,
	) {
		super(message);
		this.name = "ApiTokenActionError";
	}
}

/** Creates a new Personal Access Token and prepends it to the session cache. */
export function useCreateApiTokenMutation(sessionId: string) {
	const queryClient = useQueryClient();
	const { queryKey } = apiTokensQueryOptions(sessionId);

	return useMutation<CreatedApiToken, Error, TokenName>({
		mutationFn: async (name) => {
			try {
				const response = await authenticatedRequest<unknown>({
					method: "POST",
					url: API_TOKENS_PATH,
					headers: { "X-Requested-With": "XmlHttpRequest" },
					data: { name },
				});
				const parsed = parseCreatedApiToken(response);
				if (parsed._tag === "err") {
					throw parsed.error;
				}
				return parsed.value;
			} catch (error) {
				if (
					error instanceof AuthenticationRequiredError ||
					error instanceof SessionRecoveredError
				) {
					throw error;
				}
				if (isAxiosError(error)) {
					const code = readApiErrorCode(error.response?.data);
					if (code === "api_token_limit_reached") {
						void queryClient.invalidateQueries({ queryKey });
						throw new ApiTokenActionError(
							"limit_reached",
							"You have reached the maximum number of active API keys. Revoke an unused key to create a new one.",
						);
					}
					if (code === "invalid_token_name") {
						throw new ApiTokenActionError(
							"invalid_name",
							"Enter a valid key name (1 to 60 characters).",
						);
					}
				}
				throw new ApiTokenActionError(
					"unavailable",
					"Could not create API key right now. Try again.",
				);
			}
		},
		onSuccess: async (created) => {
			await queryClient.cancelQueries({ queryKey, exact: true });
			queryClient.setQueryData(queryKey, (current) =>
				current
					? {
							...current,
							tokens: [
								created.apiToken,
								...current.tokens.filter(
									(item) => item.id !== created.apiToken.id,
								),
							],
						}
					: current,
			);
		},
	});
}

/** Revokes an active Personal Access Token and removes it from the session cache. */
export function useRevokeApiTokenMutation(sessionId: string) {
	const queryClient = useQueryClient();
	const { queryKey } = apiTokensQueryOptions(sessionId);

	return useMutation<ApiTokenId, Error, ApiTokenId>({
		mutationFn: async (tokenId) => {
			try {
				await authenticatedRequest<void>({
					method: "DELETE",
					url: `${API_TOKENS_PATH}/${encodeURIComponent(tokenId)}`,
					headers: { "X-Requested-With": "XmlHttpRequest" },
				});
				return tokenId;
			} catch (error) {
				if (
					error instanceof AuthenticationRequiredError ||
					error instanceof SessionRecoveredError
				) {
					throw error;
				}
				if (isAxiosError(error) && error.response?.status === 404) {
					// Already revoked in another tab; sync the local list cleanly.
					return tokenId;
				}
				throw new ApiTokenActionError(
					"unavailable",
					"Could not revoke API key right now. Try again.",
				);
			}
		},
		onSuccess: async (revokedId) => {
			await queryClient.cancelQueries({ queryKey, exact: true });
			queryClient.setQueryData(queryKey, (current) =>
				current
					? {
							...current,
							tokens: current.tokens.filter((item) => item.id !== revokedId),
						}
					: current,
			);
		},
		onError: () => {
			void queryClient.invalidateQueries({ queryKey });
		},
	});
}
