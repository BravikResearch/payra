import {
	type QueryClient,
	useMutation,
	useQueryClient,
} from "@tanstack/react-query";
import { isAxiosError } from "axios";
import { analyticsQueryKey } from "@/modules/analytics/queries";
import {
	AuthenticationRequiredError,
	SessionRecoveredError,
} from "@/modules/auth/refresh";
import { creditBalanceQueryOptions } from "@/modules/billing/queries";
import { readApiErrorCode } from "@/shared/api/request";
import { SMS_JOBS_PATH } from "./message-job-list";
import { messageJobsQueryKey, savedRecipientsQueryOptions } from "./queries";
import {
	parseSavedRecipient,
	RECIPIENTS_PATH,
	type RecipientFields,
	type RecipientId,
	SAVED_RECIPIENT_LIMIT_MESSAGE,
	type SavedRecipient,
} from "./recipient";
import {
	type ScheduleInput,
	ScheduleSaveError,
	saveSchedule,
} from "./schedule-api";
import { SMS_PART_LIMIT_MESSAGE } from "./sms-parts";
import { type SmsRequest, useSmsRequest } from "./sms-request";

const RECIPIENT_LIMIT_ERROR = "sms_recipient_limit_reached";

interface UpdateRecipientInput {
	readonly id: RecipientId;
	readonly changes: Partial<RecipientFields>;
}

function useUpdateRecipientsCache(sessionId: string) {
	const queryClient = useQueryClient();
	const { queryKey } = savedRecipientsQueryOptions(sessionId);

	return async (
		update: (current: readonly SavedRecipient[]) => SavedRecipient[],
	) => {
		await queryClient.cancelQueries({ queryKey, exact: true });
		queryClient.setQueryData(queryKey, (current) =>
			current ? update(current) : current,
		);
		void queryClient.invalidateQueries({
			queryKey: messageJobsQueryKey(sessionId),
		});
	};
}

function upsertSavedRecipient(
	current: readonly SavedRecipient[],
	saved: SavedRecipient,
) {
	// The API returns recipients ordered by their normalized phone numbers.
	const next = current.filter(({ id }) => id !== saved.id);
	const index = next.findIndex(({ phone }) => phone > saved.phone);
	next.splice(index === -1 ? next.length : index, 0, saved);
	return next;
}

async function writeRecipient(
	request: SmsRequest,
	method: "POST" | "PATCH",
	url: string,
	data: Partial<RecipientFields>,
) {
	return parseSavedRecipient(
		await request({
			method,
			url,
			headers: { "X-Requested-With": "XmlHttpRequest" },
			data,
		}),
	);
}

/** Saves a new recipient and adds the server response to the session's list. */
export function useSaveRecipient(sessionId: string) {
	const request = useSmsRequest();
	const updateCache = useUpdateRecipientsCache(sessionId);
	const queryClient = useQueryClient();
	const { queryKey } = savedRecipientsQueryOptions(sessionId);
	return useMutation({
		networkMode: "always",
		gcTime: 0,
		mutationFn: (data: RecipientFields) =>
			writeRecipient(request, "POST", RECIPIENTS_PATH, data),
		onSuccess: (saved) =>
			updateCache((current) => upsertSavedRecipient(current, saved)),
		onError: (error) => {
			if (
				isAxiosError<unknown>(error) &&
				readApiErrorCode(error.response?.data) === RECIPIENT_LIMIT_ERROR
			) {
				void queryClient.invalidateQueries({ queryKey, exact: true });
			}
		},
	});
}

/** Identifies pending changes to saved recipients for this session. */
export function savedRecipientChangeKey(sessionId: string) {
	return ["sms", "recipients", sessionId, "change"] as const;
}

/** Updates a saved recipient and refreshes its cached details by ID. */
export function useUpdateRecipient(sessionId: string) {
	const request = useSmsRequest();
	const updateCache = useUpdateRecipientsCache(sessionId);
	return useMutation({
		mutationKey: [...savedRecipientChangeKey(sessionId), "update"],
		networkMode: "always",
		retry: false,
		gcTime: 0,
		mutationFn: ({ id, changes }: UpdateRecipientInput) =>
			writeRecipient(request, "PATCH", `${RECIPIENTS_PATH}/${id}`, changes),
		onSuccess: (saved) =>
			updateCache((current) => upsertSavedRecipient(current, saved)),
	});
}

/** Removes the saved recipient from the cache and draft before the mutation settles. */
export function useDeleteRecipient(
	sessionId: string,
	onDeleted: (id: RecipientId) => void,
) {
	const request = useSmsRequest();
	const updateCache = useUpdateRecipientsCache(sessionId);
	return useMutation({
		mutationKey: [...savedRecipientChangeKey(sessionId), "delete"],
		networkMode: "always",
		retry: false,
		gcTime: 0,
		mutationFn: async (id: RecipientId) => {
			try {
				await request({
					method: "DELETE",
					url: `${RECIPIENTS_PATH}/${id}`,
					headers: { "X-Requested-With": "XmlHttpRequest" },
				});
			} catch (error) {
				// A retry can find the recipient already removed after a lost reply.
				const response = isAxiosError<unknown>(error)
					? error.response
					: undefined;
				if (
					response?.status !== 404 ||
					readApiErrorCode(response.data) !== "recipient_not_found"
				) {
					throw error;
				}
			}
		},
		onSuccess: async (_result, id) => {
			await updateCache((current) =>
				current.filter((recipient) => recipient.id !== id),
			);
			onDeleted(id);
		},
	});
}

/** Returns the message to show when a recipient write fails. */
export function recipientErrorMessage(
	error: unknown,
	action: "save" | "delete",
): string {
	if (
		error instanceof AuthenticationRequiredError ||
		error instanceof SessionRecoveredError
	) {
		return error.message;
	}

	if (isAxiosError<unknown>(error)) {
		switch (readApiErrorCode(error.response?.data)) {
			case "invalid_recipient":
				return "Enter a valid Bangladeshi mobile number.";
			case "invalid_recipient_name":
				return "Enter a valid contact name.";
			case "recipient_phone_already_saved":
				return "This phone number is already saved.";
			case RECIPIENT_LIMIT_ERROR:
				return SAVED_RECIPIENT_LIMIT_MESSAGE;
			case "recipient_not_found":
				return "This recipient is no longer available.";
		}
	}

	return `Could not ${action} the recipient. Try again.`;
}

function invalidateJobViews(queryClient: QueryClient, sessionId: string) {
	return Promise.all([
		queryClient.invalidateQueries({ queryKey: messageJobsQueryKey(sessionId) }),
		queryClient.invalidateQueries({ queryKey: analyticsQueryKey(sessionId) }),
	]);
}

function useMessageJobMutation<TInput, TData>(
	sessionId: string,
	mutationFn: (input: TInput) => Promise<TData>,
) {
	const queryClient = useQueryClient();
	const { queryKey: balanceKey } = creditBalanceQueryOptions(sessionId);
	return useMutation({
		networkMode: "always",
		retry: false,
		gcTime: 0,
		mutationFn,
		onSettled: () =>
			Promise.all([
				invalidateJobViews(queryClient, sessionId),
				queryClient.invalidateQueries({ queryKey: balanceKey, exact: true }),
			]),
	});
}

async function deleteMessageJob(request: SmsRequest, jobId: string) {
	try {
		await request({
			method: "DELETE",
			url: `${SMS_JOBS_PATH}/${encodeURIComponent(jobId)}`,
			headers: { "X-Requested-With": "XmlHttpRequest" },
		});
	} catch (error) {
		// A previous request may have deleted the job before its reply was lost.
		const response = isAxiosError<unknown>(error) ? error.response : undefined;
		if (
			response?.status !== 404 ||
			readApiErrorCode(response.data) !== "sms_job_not_found"
		) {
			throw error;
		}
	}
}

function isMessageJobSendingError(error: unknown) {
	return (
		isAxiosError<unknown>(error) &&
		readApiErrorCode(error.response?.data) === "sms_job_sending"
	);
}

/** Deletes one job using the existing history write and cache refresh. */
export function useDeleteMessageJob(sessionId: string) {
	const request = useSmsRequest();
	return useMessageJobMutation(sessionId, (jobId: string) =>
		deleteMessageJob(request, jobId),
	);
}

/** Removes the selected jobs independently, then refreshes history once. */
export function useDeleteMessageJobs(sessionId: string) {
	const request = useSmsRequest();
	return useMessageJobMutation(sessionId, async (jobIds: readonly string[]) => {
		const results = await Promise.allSettled(
			jobIds.map((jobId) => deleteMessageJob(request, jobId)),
		);
		const failures = results.filter((result) => result.status === "rejected");
		const sending = failures.filter(({ reason }) =>
			isMessageJobSendingError(reason),
		).length;
		return {
			deleted: results.length - failures.length,
			sending,
			unconfirmed: failures.length - sending,
		};
	});
}

/** Returns the feedback for a failed attempt to delete a job. */
export function messageJobDeleteError(error: unknown): string {
	if (
		error instanceof AuthenticationRequiredError ||
		error instanceof SessionRecoveredError
	) {
		return error.message;
	}
	if (isMessageJobSendingError(error)) {
		return "This message is sending. Try again when it finishes.";
	}
	return "Couldn’t confirm deletion. Try again.";
}

/** Updates only the edited fields of a queued job. */
export function useEditMessageJob(sessionId: string) {
	const request = useSmsRequest();
	return useMessageJobMutation(
		sessionId,
		({
			jobId,
			message,
			sendAt,
		}: {
			jobId: string;
			message?: string;
			sendAt?: string;
		}) =>
			request({
				method: "PATCH",
				url: `${SMS_JOBS_PATH}/${encodeURIComponent(jobId)}`,
				headers: { "X-Requested-With": "XmlHttpRequest" },
				data: { message, send_at: sendAt },
			}),
	);
}

/** Explains an edit failure and whether this job can still be edited. */
export function messageJobEditFeedback(error: unknown) {
	if (
		error instanceof AuthenticationRequiredError ||
		error instanceof SessionRecoveredError
	) {
		return { message: error.message };
	}

	const code = isAxiosError<unknown>(error)
		? readApiErrorCode(error.response?.data)
		: undefined;
	switch (code) {
		case "sms_job_not_queued":
			return {
				message: "This message is no longer queued.",
				unavailable: true,
			};
		case "sms_job_not_found":
			return {
				message: "This message is no longer available.",
				unavailable: true,
			};
		case "send_time_too_soon":
			return { message: "Choose a send time at least 2 minutes ahead." };
		case "send_time_outside_credit_validity":
			return { message: "Choose a time before your credits expire." };
		case "sms_credit_balance_inactive":
			return { message: "There’s no active credit balance for this edit." };
		case "insufficient_sms_credits":
			return { message: "Not enough credits to make this message longer." };
		case "message_too_long":
			return { message: SMS_PART_LIMIT_MESSAGE };
		case "invalid_message":
			return { message: "Enter a valid SMS message." };
		default:
			return { message: "Couldn’t confirm the changes. Try again." };
	}
}

/** Saves a schedule once and exposes the request state to the composer. */
export function useScheduleSms(sessionId: string) {
	const request = useSmsRequest();
	const queryClient = useQueryClient();
	const { queryKey: balanceKey } = creditBalanceQueryOptions(sessionId);
	return useMutation({
		networkMode: "always",
		retry: false,
		gcTime: 0,
		mutationFn: async (input: ScheduleInput) => {
			const result = await saveSchedule(input, request);
			if (result._tag === "error") throw result.error;
		},
		onSettled: (_, error) => {
			const outcome =
				error instanceof ScheduleSaveError ? error.outcome : undefined;
			const mayHaveScheduled = !error || outcome === "unconfirmed";
			if (mayHaveScheduled) {
				void invalidateJobViews(queryClient, sessionId);
			}
			if (mayHaveScheduled || outcome === "credit_rejected") {
				return queryClient.invalidateQueries({
					queryKey: balanceKey,
					exact: true,
				});
			}
		},
	});
}
