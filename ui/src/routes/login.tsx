import { RiHomeLine, RiMailSendLine } from "@remixicon/react";
import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { type MouseEvent, useState } from "react";
import { AuthCard } from "@/components/application/auth/auth-card";
import { Button } from "@/components/base/buttons/button";
import { IconLinkButton } from "@/components/base/buttons/icon-button";
import { LinkButton } from "@/components/base/buttons/link-button";
import { Divider } from "@/components/base/divider/divider";
import { GoogleSignInButton } from "@/modules/auth/GoogleSignInButton";
import {
	redirectIfSignedInBeforeLoad,
	useRedirectIfSignedIn,
} from "@/modules/auth/use-redirect-if-signed-in";
import { BetaWaitlistModal } from "@/modules/beta/BetaWaitlistModal";
import { PayraLogo } from "@/shared/components/PayraLogo";

export const Route = createFileRoute("/login")({
	beforeLoad: redirectIfSignedInBeforeLoad,
	component: RouteComponent,
});

function RouteComponent() {
	const navigate = useNavigate();
	const { checkedSignedOut } = Route.useRouteContext();
	const canShowPage = useRedirectIfSignedIn(checkedSignedOut);
	const [blockedEmail, setBlockedEmail] = useState<string | null>(null);
	const [waitlistOpen, setWaitlistOpen] = useState(false);

	if (!canShowPage) return null;

	function goHome(event: MouseEvent<HTMLAnchorElement>) {
		if (
			event.button !== 0 ||
			event.metaKey ||
			event.ctrlKey ||
			event.shiftKey ||
			event.altKey
		) {
			return;
		}
		event.preventDefault();
		void navigate({ to: "/" });
	}

	return (
		<main className="relative grid min-h-screen place-items-center p-6">
			<IconLinkButton
				href="/"
				icon={RiHomeLine}
				aria-label="Home"
				title="Home"
				onClick={goHome}
				className="absolute top-6 start-6"
			/>
			<AuthCard
				centered
				title="Sign in to Payra"
				description="Private beta access is currently invite-only."
				logo={<PayraLogo className="size-10 rounded-xl shadow-card" />}
			>
				<div className="flex flex-col gap-4">
					<GoogleSignInButton onBetaAccessRequired={setBlockedEmail} />

					{blockedEmail ? (
						<div className="flex flex-col gap-3 rounded-2xl border border-border-button-default bg-background-secondary-default p-4 text-start">
							<div className="flex flex-col gap-1">
								<p className="text-body-medium text-text-primary">
									Beta invite required
								</p>
								<p className="text-body-2-regular text-text-secondary">
									<span className="text-body-2-medium text-text-primary">
										{blockedEmail}
									</span>{" "}
									is not approved for the private beta yet.
								</p>
							</div>
							<Button
								type="button"
								variant="secondary"
								size="small"
								leadingIcon={RiMailSendLine}
								onClick={() => setWaitlistOpen(true)}
							>
								Request access with this email
							</Button>
						</div>
					) : null}

					<Divider />

					<p className="text-center text-body-2-regular text-text-secondary">
						Not invited yet?{" "}
						<LinkButton onClick={() => setWaitlistOpen(true)}>
							Request beta access
						</LinkButton>
					</p>
				</div>
			</AuthCard>

			<BetaWaitlistModal
				isOpen={waitlistOpen}
				initialEmail={blockedEmail ?? ""}
				onOpenChange={setWaitlistOpen}
			/>
		</main>
	);
}
