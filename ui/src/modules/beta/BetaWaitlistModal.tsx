import { RiCheckLine, RiMailSendLine } from "@remixicon/react";
import { type FormEvent, useEffect, useState } from "react";
import { Button } from "@/components/base/buttons/button";
import { Input } from "@/components/base/input/input";
import {
	Modal,
	ModalBody,
	ModalFooter,
	ModalHeader,
} from "@/components/base/modal/modal";
import { Textarea } from "@/components/base/textarea/textarea";
import {
	InvalidWaitlistFieldError,
	MAX_WAITLIST_NAME_CHARS,
	MAX_WAITLIST_NOTE_CHARS,
	parseWaitlistInput,
	submitWaitlistRequest,
	type WaitlistOutcome,
} from "./waitlist";

export interface BetaWaitlistModalProps {
	readonly isOpen: boolean;
	readonly initialEmail?: string;
	readonly onOpenChange: (open: boolean) => void;
}

/** Modal form allowing visitors to request Private Beta access for their Google email. */
export function BetaWaitlistModal({
	isOpen,
	initialEmail = "",
	onOpenChange,
}: BetaWaitlistModalProps) {
	const [email, setEmail] = useState(initialEmail);
	const [name, setName] = useState("");
	const [note, setNote] = useState("");
	const [pending, setPending] = useState(false);
	const [outcome, setOutcome] = useState<WaitlistOutcome | null>(null);
	const [fieldErrors, setFieldErrors] = useState<{
		email?: string;
		name?: string;
		note?: string;
	}>({});
	const [submitError, setSubmitError] = useState<string | null>(null);

	useEffect(() => {
		if (isOpen) {
			setEmail(initialEmail);
			setName("");
			setNote("");
			setOutcome(null);
			setFieldErrors({});
			setSubmitError(null);
		}
	}, [isOpen, initialEmail]);

	const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
		event.preventDefault();
		const parsed = parseWaitlistInput(email, name, note);
		if (parsed._tag === "err") {
			setFieldErrors({ [parsed.error.field]: parsed.error.message });
			setSubmitError(null);
			return;
		}

		setFieldErrors({});
		setSubmitError(null);
		setPending(true);
		try {
			const status = await submitWaitlistRequest(parsed.value);
			setOutcome(status);
		} catch (error) {
			if (error instanceof InvalidWaitlistFieldError) {
				setFieldErrors({ [error.field]: error.message });
			} else {
				setSubmitError(
					error instanceof Error
						? error.message
						: "Could not submit your request right now.",
				);
			}
		} finally {
			setPending(false);
		}
	};

	return (
		<Modal
			size="sm"
			isOpen={isOpen}
			onOpenChange={onOpenChange}
			isDismissable={!pending}
			isKeyboardDismissDisabled={pending}
		>
			{({ close }) =>
				outcome ? (
					<>
						<ModalHeader
							title={
								outcome === "approved"
									? "You already have beta access"
									: "You're on the waitlist"
							}
							description={
								outcome === "approved"
									? "This Google email is already approved. Close this dialog and click Continue with Google to sign in."
									: "Thanks for your interest in Payra. We'll review your request and approve your Google email shortly."
							}
							icon={RiCheckLine}
						/>
						<ModalFooter>
							<Button type="button" variant="primary" onClick={close}>
								Done
							</Button>
						</ModalFooter>
					</>
				) : (
					<form onSubmit={(event) => void handleSubmit(event)}>
						<ModalHeader
							title="Request beta access"
							description="Payra is currently in private beta. Enter the Google email you'll use to sign in."
							icon={RiMailSendLine}
						/>
						<ModalBody className="flex flex-col gap-4">
							<Input
								autoFocus
								type="email"
								label="Google email"
								placeholder="you@gmail.com"
								autoComplete="email"
								value={email}
								isRequired
								isDisabled={pending}
								isInvalid={fieldErrors.email !== undefined}
								errorMessage={fieldErrors.email}
								onChange={(value) => {
									setEmail(value);
									if (fieldErrors.email) {
										setFieldErrors((prev) => ({ ...prev, email: undefined }));
									}
								}}
							/>
							<Input
								label="Name (optional)"
								placeholder="Your name"
								autoComplete="name"
								maxLength={MAX_WAITLIST_NAME_CHARS}
								value={name}
								isDisabled={pending}
								isInvalid={fieldErrors.name !== undefined}
								errorMessage={fieldErrors.name}
								onChange={(value) => {
									setName(value);
									if (fieldErrors.name) {
										setFieldErrors((prev) => ({ ...prev, name: undefined }));
									}
								}}
							/>
							<Textarea
								label="How will you use Payra? (optional)"
								placeholder="e.g. Birthday reminders, family check-ins, MCP automation"
								rows={3}
								maxLength={MAX_WAITLIST_NOTE_CHARS}
								showCount
								value={note}
								isDisabled={pending}
								isInvalid={fieldErrors.note !== undefined}
								hint={fieldErrors.note}
								onChange={(value) => {
									setNote(value);
									if (fieldErrors.note) {
										setFieldErrors((prev) => ({ ...prev, note: undefined }));
									}
								}}
							/>
							{submitError ? (
								<p
									role="alert"
									className="text-body-2-regular text-text-error-primary"
								>
									{submitError}
								</p>
							) : null}
						</ModalBody>
						<ModalFooter>
							<Button
								type="button"
								variant="secondary"
								disabled={pending}
								onClick={close}
							>
								Cancel
							</Button>
							<Button
								type="submit"
								variant="primary"
								disabled={pending || email.trim().length === 0}
								aria-busy={pending || undefined}
							>
								{pending ? "Submitting…" : "Request access"}
							</Button>
						</ModalFooter>
					</form>
				)
			}
		</Modal>
	);
}
