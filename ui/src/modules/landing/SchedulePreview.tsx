import { fromAbsolute, toCalendarDate, toTime } from "@internationalized/date";
import { RiLockLine } from "@remixicon/react";
import {
	QueryClient,
	QueryClientProvider,
	useQuery,
} from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { ModalContext } from "react-aria-components";
import { DashboardSidebar } from "@/components/application/dashboard/dashboard-sidebar";
import { DashboardTeamMenu } from "@/components/application/dashboard/dashboard-team-menu";
import { DashboardUserMenu } from "@/components/application/dashboard/dashboard-user-menu";
import { Button } from "@/components/base/buttons/button";
import { Toaster } from "@/components/base/toast/toast";
import { formatCredits } from "@/modules/billing/credit-format";
import { creditBalanceQueryOptions } from "@/modules/billing/queries";
import { SidebarCreditSummary } from "@/modules/billing/SidebarCreditBalance";
import { sidebarNavigation } from "@/modules/layout/sidebar-navigation";
import { MessagesList } from "@/modules/messages/MessagesPage";
import { ScheduleMessageForm } from "@/modules/messages/ScheduleMessagePage";
import { SCHEDULE_TIME_ZONE } from "@/modules/messages/schedule-time-zone";
import { SmsRequestContext } from "@/modules/messages/sms-request";
import { PayraLogo } from "@/shared/components/PayraLogo";
import { DemoConnectAiPreview } from "./DemoConnectAiPreview";
import { createDemoSmsWorkspace } from "./demo-sms-workspace";

const demoSession = "landing-demo";
const scheduleView = "/messages/new";
const messagesView = "/messages";
const connectAiView = "/connect-ai";
const analyticsView = "/analytics";
const demoOrder = [scheduleView, messagesView, connectAiView, analyticsView];
const demoNavigation = demoOrder.flatMap((key) => {
	const item = sidebarNavigation.find((entry) => entry.key === key);
	return item ? [{ key: item.key, label: item.label, icon: item.icon }] : [];
});
const expiryFormat = new Intl.DateTimeFormat("en", {
	dateStyle: "medium",
	timeZone: SCHEDULE_TIME_ZONE,
});
const compactPageClass = "gap-4 p-2 sm:p-3 md:p-4";
const compactTableClass =
	"min-w-[40rem] [&_th:nth-child(1)]:w-36 [&_th:nth-child(2)]:w-26 [&_th:nth-child(3)]:w-54 [&_th:nth-child(5)]:w-25";

/** A public, interactive workspace backed entirely by disposable example data. */
export function SchedulePreview() {
	const [demo] = useState(createDemoSmsWorkspace);
	const [queryClient] = useState(
		() =>
			new QueryClient({
				defaultOptions: { queries: { networkMode: "always", retry: false } },
			}),
	);

	return (
		<section
			id="preview"
			aria-labelledby="preview-title"
			className="scroll-mt-6"
		>
			<h2 id="preview-title" className="sr-only">
				Payra
			</h2>
			<div className="rounded-3xl border border-border-button-default bg-background-full shadow-card">
				<div
					aria-hidden
					className="grid grid-cols-[1fr_auto_1fr] items-center rounded-t-3xl border-b border-separator-border bg-background-full px-4 py-2.5"
				>
					<div className="flex items-center gap-1.5">
						<span className="size-2.5 rounded-full bg-border-button-hover" />
						<span className="size-2.5 rounded-full bg-border-button-hover" />
						<span className="size-2.5 rounded-full bg-border-button-hover" />
					</div>
					<div className="inline-flex items-center gap-1.5 rounded-lg bg-background-secondary-default px-3.5 py-1 font-mono text-caption-1-regular text-text-secondary">
						<RiLockLine
							aria-hidden
							className="size-3.5 shrink-0 text-foreground-icon-tertiary"
						/>
						<span>try.payra.com</span>
					</div>
					<span />
				</div>
				<QueryClientProvider client={queryClient}>
					<SmsRequestContext value={demo.request}>
						<PreviewWorkspace demo={demo} />
					</SmsRequestContext>
				</QueryClientProvider>
			</div>
			<Toaster position="bottom-end" />
		</section>
	);
}

function PreviewWorkspace({
	demo,
}: {
	demo: ReturnType<typeof createDemoSmsWorkspace>;
}) {
	const [view, setView] = useState<string>(scheduleView);
	const [rescheduleJobId, setRescheduleJobId] = useState<string>();
	const [workspaceElement, setWorkspaceElement] =
		useState<HTMLDivElement | null>(null);
	const balance = useQuery(
		creditBalanceQueryOptions(demoSession, demo.request),
	).data;
	const expiry = balance?.expiresAt;
	const initialDraft = useMemo(() => {
		const selectedTime = fromAbsolute(
			Date.parse(demo.firstSendAt),
			SCHEDULE_TIME_ZONE,
		);
		return {
			message: demo.sampleMessage,
			recipientPhone: demo.draftPhone,
			sendTimes: [
				{
					id: 0,
					value: {
						date: toCalendarDate(selectedTime),
						time: toTime(selectedTime),
					},
				},
			],
		};
	}, [demo]);
	const modalContextValue = useMemo(
		() =>
			workspaceElement ? { UNSTABLE_portalContainer: workspaceElement } : null,
		[workspaceElement],
	);

	function changeView(next: string) {
		if (
			next !== scheduleView &&
			next !== messagesView &&
			next !== connectAiView
		) {
			return;
		}
		setRescheduleJobId(undefined);
		setView(next);
	}

	return (
		<div
			ref={setWorkspaceElement}
			className="landing-preview-workspace relative flex flex-col items-stretch gap-3 rounded-b-3xl bg-background-full p-2 sm:p-3 md:min-h-[700px] md:flex-row"
		>
			<ModalContext.Provider value={modalContextValue}>
				<DashboardSidebar
					className="hidden h-auto md:flex"
					selected={view}
					items={demoNavigation}
					onNavigate={changeView}
					renderUserMenu={(props) => (
						<DashboardUserMenu
							{...props}
							name="Payra"
							initials="P"
							avatar={<PayraLogo className="size-8 rounded-full shadow-xs" />}
						>
							<p className="p-3 text-body-regular text-text-secondary">
								Sample workspace
							</p>
						</DashboardUserMenu>
					)}
					renderTeamMenu={(props) => (
						<DashboardTeamMenu
							{...props}
							name="Ivan"
							email="ivan@example.com"
							footer={null}
						>
							<span className="sr-only">Ivan</span>
						</DashboardTeamMenu>
					)}
					beforeThemeToggle={
						balance &&
						expiry && (
							<SidebarCreditSummary
								label={formatCredits(balance.availableCredits)}
								detail={`Expires ${expiryFormat.format(new Date(expiry))}`}
								expiresAt={expiry}
							/>
						)
					}
				/>
				<nav
					aria-label="Demo workspace navigation"
					className="flex flex-wrap gap-2 px-2 pt-2 md:hidden"
				>
					{demoNavigation.map(({ key, label, icon }) => (
						<Button
							key={key}
							size="small"
							leadingIcon={icon}
							variant={view === key ? "primary" : "secondary"}
							aria-pressed={view === key}
							onClick={() => changeView(key)}
						>
							{label}
						</Button>
					))}
				</nav>
				<div className="@container min-w-0 flex-1">
					{view === scheduleView ? (
						<ScheduleMessageForm
							key={rescheduleJobId ?? scheduleView}
							sessionId={demoSession}
							rescheduleJobId={rescheduleJobId}
							initialDraft={rescheduleJobId ? undefined : initialDraft}
							onRescheduled={() => setRescheduleJobId(undefined)}
							recipientPageSize={5}
							className={compactPageClass}
						/>
					) : view === connectAiView ? (
						<DemoConnectAiPreview className={compactPageClass} />
					) : (
						<MessagesList
							sessionId={demoSession}
							className={compactPageClass}
							tableClassName={compactTableClass}
							onReschedule={(jobId) => {
								setRescheduleJobId(jobId);
								setView(scheduleView);
							}}
						/>
					)}
				</div>
			</ModalContext.Provider>
		</div>
	);
}
