import { createFileRoute } from "@tanstack/react-router";
import { ConnectAiPage } from "@/modules/tokens/ConnectAiPage";

export const Route = createFileRoute("/_protected/connect-ai")({
	component: ConnectAiPage,
});
