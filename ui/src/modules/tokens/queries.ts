import { queryOptions } from "@tanstack/react-query";
import { authenticatedRequest } from "@/shared/api/request";
import { API_TOKENS_PATH, parseApiTokenList } from "./api-token";

/** Fetches and parses the signed-in account's active Personal Access Tokens. */
export function apiTokensQueryOptions(sessionId: string) {
	return queryOptions({
		queryKey: ["tokens", "list", sessionId] as const,
		queryFn: async ({ signal }) => {
			const response = await authenticatedRequest<unknown>({
				method: "GET",
				url: API_TOKENS_PATH,
				signal,
			});
			const parsed = parseApiTokenList(response);
			if (parsed._tag === "err") {
				throw parsed.error;
			}
			return parsed.value;
		},
		enabled: !import.meta.env.SSR,
		staleTime: 30_000,
	});
}
