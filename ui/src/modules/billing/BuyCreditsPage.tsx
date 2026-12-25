import {
	RiCheckLine,
	RiCoinsLine,
	RiFileCopyLine,
	RiMailLine,
	RiMailSendLine,
} from "@remixicon/react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Chip } from "@/components/base/badges/chip";
import { Button, ButtonLink } from "@/components/base/buttons/button";
import { Divider } from "@/components/base/divider/divider";
import {
	Modal,
	ModalBody,
	ModalFooter,
	ModalHeader,
	ModalTrigger,
} from "@/components/base/modal/modal";
import { toast } from "@/components/base/toast/toast";
import { currentAccountQueryOptions } from "@/modules/profile/queries";
import {
	type CreditPack,
	formatPackPrice,
	formatPackUnitPrice,
	previewCreditPacks,
} from "./credit-packs";

const TOP_UP_CONTACT_EMAIL = "mailboxofnabil@gmail.com";

function buildTopUpMailto(pack: CreditPack, accountEmail?: string): string {
	const subject = `Payra credit top-up — ${pack.name} (${pack.credits} credits)`;
	const body = `Hi,\n\nI'd like to top up my Payra account with the ${pack.name} (${pack.credits} credits — ${formatPackPrice(pack)}).\n\nPayra account email: ${accountEmail ?? "<your Payra email>"}\n`;
	return `mailto:${TOP_UP_CONTACT_EMAIL}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(body)}`;
}

/** Displays the prepaid SMS credit pack catalog. */
export function BuyCreditsPage() {
	const { data: account } = useQuery(currentAccountQueryOptions());

	return (
		<section
			aria-labelledby="buy-credits-title"
			className="flex min-h-full flex-col gap-4 pt-14 pe-4 pb-6 ps-6 sm:pe-6 sm:ps-10"
		>
			<header className="mx-auto flex w-full max-w-3xl flex-col gap-3">
				<div className="flex flex-col gap-1">
					<h1 id="buy-credits-title" className="text-title-2-medium">
						Buy Credits
					</h1>
					<p className="text-body-2-regular text-text-secondary">
						New accounts start with 10 free credits. Pick a pack below to
						request a top-up by email.
					</p>
				</div>
				<Divider />
			</header>

			<ul className="mx-auto grid w-full max-w-3xl gap-3 sm:grid-cols-2">
				{previewCreditPacks.map((pack) => (
					<CreditPackCard
						key={pack.code}
						pack={pack}
						accountEmail={account?.email}
					/>
				))}
			</ul>
		</section>
	);
}

interface CreditPackCardProps {
	readonly pack: CreditPack;
	readonly accountEmail?: string;
}

function CreditPackCard({ pack, accountEmail }: CreditPackCardProps) {
	const isSmallPack = pack.code === "small";
	const [copied, setCopied] = useState(false);
	const timerRef = useRef<number | null>(null);
	const mailtoHref = buildTopUpMailto(pack, accountEmail);

	useEffect(() => {
		return () => {
			if (timerRef.current !== null) {
				window.clearTimeout(timerRef.current);
			}
		};
	}, []);

	async function handleCopyEmail() {
		try {
			await navigator.clipboard.writeText(TOP_UP_CONTACT_EMAIL);
			setCopied(true);
			toast.success("Email copied");
			if (timerRef.current !== null) {
				window.clearTimeout(timerRef.current);
			}
			timerRef.current = window.setTimeout(() => setCopied(false), 1800);
		} catch {
			toast.error("Could not copy email");
		}
	}

	return (
		<li className="flex min-w-0 flex-col gap-3 rounded-3xl border border-border-button-default bg-background-full p-4 even:bg-background-secondary-default sm:p-5">
			<h2>
				<Chip color={isSmallPack ? "cyan" : "purple"}>{pack.name}</Chip>
			</h2>
			<div className="flex flex-col gap-1">
				<RiCoinsLine
					aria-hidden
					className="size-6 text-foreground-icon-secondary"
				/>
				<p className="flex flex-wrap items-baseline gap-x-2">
					<span className="text-display-4-semibold tabular-nums">
						{pack.credits}
					</span>
					<span className="text-body-regular text-text-secondary">credits</span>
				</p>
			</div>
			<div className="flex flex-col gap-1">
				<p className="text-title-1-semibold tabular-nums">
					{formatPackPrice(pack)}
				</p>
				<p className="text-body-2-regular text-text-secondary">
					{formatPackUnitPrice(pack)} per credit
				</p>
			</div>
			<ul className="flex flex-col gap-0.5 text-body-2-regular text-text-secondary">
				<li>Valid for {pack.validityDays} days</li>
				<li>One credit covers one SMS part</li>
				<li>Unused credits roll over if you top up before expiry</li>
			</ul>
			<ModalTrigger>
				<Button
					aria-label={`Buy ${pack.credits} credits`}
					variant={isSmallPack ? "secondary" : "primary"}
					className="mt-auto w-full"
				>
					Buy
				</Button>
				<Modal size="sm">
					{({ close }) => (
						<>
							<ModalHeader
								title={`Top up ${pack.credits} credits`}
								description={`Online checkout is coming soon. Email us to add the ${pack.name.toLowerCase()} (${formatPackPrice(pack)}) to your account.`}
								icon={RiMailLine}
							/>
							<ModalBody>
								<div className="flex flex-col gap-3">
									<div className="flex items-center justify-between gap-2 rounded-2xl border border-border-button-default bg-background-secondary-default p-3">
										<span className="min-w-0 truncate text-body-2-medium text-text-primary">
											{TOP_UP_CONTACT_EMAIL}
										</span>
										<Button
											variant="secondary"
											size="small"
											leadingIcon={copied ? RiCheckLine : RiFileCopyLine}
											onClick={handleCopyEmail}
										>
											{copied ? "Copied" : "Copy"}
										</Button>
									</div>
									<p className="text-body-2-regular text-text-secondary">
										{accountEmail ? (
											<>
												Include your Payra email (
												<span className="text-body-2-medium text-text-primary">
													{accountEmail}
												</span>
												) so we can credit your account right away.
											</>
										) : (
											"Include your Payra sign-in email in your message."
										)}
									</p>
								</div>
							</ModalBody>
							<ModalFooter>
								<Button variant="secondary" onClick={close}>
									Close
								</Button>
								<ButtonLink href={mailtoHref} leadingIcon={RiMailSendLine}>
									Send email
								</ButtonLink>
							</ModalFooter>
						</>
					)}
				</Modal>
			</ModalTrigger>
		</li>
	);
}
