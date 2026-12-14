import { isAxiosError } from "axios";
import { api } from "@/shared/api/client";
import { readApiErrorCode } from "@/shared/api/request";

declare const waitlistEmailBrand: unique symbol;

/** Branded, trimmed lowercase email address for a beta waitlist request. */
export type WaitlistEmail = string & {
	readonly [waitlistEmailBrand]: "WaitlistEmail";
};

/** Discriminated result for waitlist input validation. */
export type ParseResult<T, E extends Error> =
	| { readonly _tag: "ok"; readonly value: T }
	| { readonly _tag: "err"; readonly error: E };

/** Raised when a waitlist form field fails domain validation. */
export class InvalidWaitlistFieldError extends Error {
	readonly _tag = "InvalidWaitlistFieldError" as const;

	constructor(
		readonly field: "email" | "name" | "note",
		message: string,
	) {
		super(message);
		this.name = "InvalidWaitlistFieldError";
	}
}

/** Server response status after submitting a beta access request. */
export type WaitlistOutcome = "pending" | "approved";

/** Validated waitlist submission payload sent to `POST /api/beta/waitlist`. */
export interface WaitlistSubmission {
	readonly email: WaitlistEmail;
	readonly name?: string;
	readonly note?: string;
}

const BETA_WAITLIST_PATH = "/api/beta/waitlist";
export const MAX_WAITLIST_NAME_CHARS = 80;
export const MAX_WAITLIST_NOTE_CHARS = 500;

/**
 * Validate and normalize user-entered waitlist fields before submission.
 *
 * @param rawEmail - Email field value.
 * @param rawName - Optional name field value.
 * @param rawNote - Optional note field value.
 * @returns Validated submission payload or field-scoped error.
 */
export function parseWaitlistInput(
	rawEmail: string,
	rawName: string,
	rawNote: string,
): ParseResult<WaitlistSubmission, InvalidWaitlistFieldError> {
	const email = rawEmail.trim().toLowerCase();
	if (!isValidEmail(email)) {
		return {
			_tag: "err",
			error: new InvalidWaitlistFieldError(
				"email",
				"Enter a valid Google email address.",
			),
		};
	}

	const name = rawName.trim();
	if ([...name].length > MAX_WAITLIST_NAME_CHARS) {
		return {
			_tag: "err",
			error: new InvalidWaitlistFieldError(
				"name",
				`Name must be ${MAX_WAITLIST_NAME_CHARS} characters or fewer.`,
			),
		};
	}

	const note = rawNote.trim();
	if ([...note].length > MAX_WAITLIST_NOTE_CHARS) {
		return {
			_tag: "err",
			error: new InvalidWaitlistFieldError(
				"note",
				`Note must be ${MAX_WAITLIST_NOTE_CHARS} characters or fewer.`,
			),
		};
	}

	return {
		_tag: "ok",
		value: {
			// SAFETY: Verified non-empty trimmed lowercase email with valid local@domain.tld shape.
			email: email as WaitlistEmail,
			...(name.length > 0 ? { name } : {}),
			...(note.length > 0 ? { note } : {}),
		},
	};
}

/**
 * Submit a beta waitlist request to Payra's public waitlist endpoint.
 *
 * @param submission - Validated waitlist payload.
 * @returns `"pending"` or `"approved"` when the server accepts the request.
 */
export async function submitWaitlistRequest(
	submission: WaitlistSubmission,
): Promise<WaitlistOutcome> {
	try {
		const response = await api.post<unknown>(BETA_WAITLIST_PATH, submission, {
			headers: { "X-Requested-With": "XmlHttpRequest" },
		});
		if (
			typeof response.data === "object" &&
			response.data !== null &&
			"status" in response.data &&
			(response.data.status === "pending" ||
				response.data.status === "approved")
		) {
			return response.data.status;
		}
		throw new Error("Unexpected response from server. Please try again.");
	} catch (error) {
		if (isAxiosError(error)) {
			const code = readApiErrorCode(error.response?.data);
			if (code === "invalid_waitlist_email") {
				throw new InvalidWaitlistFieldError(
					"email",
					"Enter a valid Google email address.",
				);
			}
			if (code === "invalid_waitlist_name") {
				throw new InvalidWaitlistFieldError(
					"name",
					`Name must be ${MAX_WAITLIST_NAME_CHARS} characters or fewer.`,
				);
			}
			if (code === "invalid_waitlist_note") {
				throw new InvalidWaitlistFieldError(
					"note",
					`Note must be ${MAX_WAITLIST_NOTE_CHARS} characters or fewer.`,
				);
			}
		}
		throw new Error("Could not submit your request right now. Try again.");
	}
}

function isValidEmail(value: string): boolean {
	if (value.length < 3 || value.length > 254 || /\s/.test(value)) {
		return false;
	}
	const atIndex = value.indexOf("@");
	if (atIndex <= 0 || atIndex !== value.lastIndexOf("@")) {
		return false;
	}
	const domain = value.slice(atIndex + 1);
	return (
		domain.length > 0 &&
		domain.includes(".") &&
		!domain.startsWith(".") &&
		!domain.endsWith(".") &&
		!domain.includes("..")
	);
}
