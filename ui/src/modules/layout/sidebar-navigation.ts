import {
	RiBarChartLine,
	RiCalendarScheduleLine,
	RiCoinLine,
	RiMessage2Line,
	RiSparklingLine,
} from "@remixicon/react";

/** The workspace routes shown in both the app sidebar and its public preview. */
export const sidebarNavigation = [
	{
		key: "/messages/new",
		label: "Schedule SMS",
		icon: RiCalendarScheduleLine,
		href: "/messages/new",
	},
	{
		key: "/messages",
		label: "Messages",
		icon: RiMessage2Line,
		href: "/messages",
	},
	{
		key: "/analytics",
		label: "Analytics",
		icon: RiBarChartLine,
		href: "/analytics",
	},
	{
		key: "/billing",
		label: "Buy Credits",
		icon: RiCoinLine,
		href: "/billing",
	},
	{
		key: "/connect-ai",
		label: "Connect with AI",
		icon: RiSparklingLine,
		href: "/connect-ai",
	},
];
