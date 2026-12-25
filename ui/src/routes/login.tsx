import { RiHomeLine } from "@remixicon/react";
import { createFileRoute, useNavigate } from "@tanstack/react-router";
import type { MouseEvent } from "react";
import { AuthCard } from "@/components/application/auth/auth-card";
import { IconLinkButton } from "@/components/base/buttons/icon-button";
import { GoogleSignInButton } from "@/modules/auth/GoogleSignInButton";
import {
	redirectIfSignedInBeforeLoad,
	useRedirectIfSignedIn,
} from "@/modules/auth/use-redirect-if-signed-in";
import { PayraLogo } from "@/shared/components/PayraLogo";

export const Route = createFileRoute("/login")({
	beforeLoad: redirectIfSignedInBeforeLoad,
	component: RouteComponent,
});

function RouteComponent() {
	const navigate = useNavigate();
	const { checkedSignedOut } = Route.useRouteContext();
	const canShowPage = useRedirectIfSignedIn(checkedSignedOut);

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
				description="Sign in with Google to get 10 free SMS credits."
				logo={<PayraLogo className="size-10 rounded-xl shadow-card" />}
			>
				<GoogleSignInButton />
			</AuthCard>
		</main>
	);
}
