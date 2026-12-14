import {
	RiCalendarScheduleLine,
	RiCheckboxCircleFill,
	RiCoinsLine,
	RiEditLine,
	RiSparklingLine,
	RiTerminalBoxLine,
} from "@remixicon/react";
import {
	AnimatePresence,
	motion,
	useInView,
	useReducedMotion,
} from "motion/react";
import { useEffect, useRef, useState } from "react";
import { Chip } from "@/components/base/badges/chip";
import { Divider } from "@/components/base/divider/divider";
import { PillTab, PillTabList } from "@/components/base/tabs/pill-tab";

interface McpDemoScenario {
	readonly id: "schedule" | "edit" | "credits";
	readonly label: string;
	readonly icon: typeof RiCalendarScheduleLine;
	readonly prompt: string;
	readonly calls: readonly {
		readonly tool: string;
		readonly detail: string;
	}[];
	readonly reply: string;
	readonly badge: string;
}

const SCENARIO_DURATION_MS = 2800;

const SCENARIOS: readonly McpDemoScenario[] = [
	{
		id: "schedule",
		label: "Schedule",
		icon: RiCalendarScheduleLine,
		prompt: "Wish Mom happy birthday on Dec 31 at 12:01 AM.",
		calls: [
			{ tool: "list_contacts", detail: "Matched Mom (+88017••••60)" },
			{ tool: "schedule_sms", detail: "Dec 31 · 12:01 AM · 1 credit" },
		],
		reply:
			'Scheduled "Happy Birthday Mom" to Mom for Dec 31 at 12:01 AM (Asia/Dhaka). 1 credit reserved.',
		badge: "Queued",
	},
	{
		id: "edit",
		label: "Edit",
		icon: RiEditLine,
		prompt: "Move my queued reminder for Maya to 6:30 PM.",
		calls: [
			{ tool: "list_messages", detail: "Found 1 queued job for Maya" },
			{ tool: "edit_sms", detail: "Updated send time → 6:30 PM" },
		],
		reply:
			"Done — moved Maya's queued reminder to 6:30 PM (Asia/Dhaka). No extra credits needed.",
		badge: "Updated",
	},
	{
		id: "credits",
		label: "Credits",
		icon: RiCoinsLine,
		prompt: "How many Payra SMS credits do I have left?",
		calls: [
			{ tool: "get_credit_balance", detail: "38 available · 1 reserved" },
		],
		reply:
			"You have 38 available SMS credits right now, with 1 credit reserved for an upcoming scheduled message.",
		badge: "38 available",
	},
];

const SUPPORTED_CLIENTS = [
	{ name: "Claude", color: "orange" },
	{ name: "Gemini", color: "blue" },
	{ name: "Cursor", color: "purple" },
	{ name: "Antigravity", color: "cyan" },
] as const;

/** Landing page showcase of Payra's built-in Remote MCP server. */
export function McpShowcase() {
	const sectionRef = useRef<HTMLElement>(null);
	const inView = useInView(sectionRef, { amount: 0.35 });
	const reducedMotion = Boolean(useReducedMotion());
	const [cycle, setCycle] = useState({ index: 0, version: 0 });

	const isPlaying = inView && !reducedMotion;

	useEffect(() => {
		if (!isPlaying) return;
		const timer = window.setTimeout(() => {
			setCycle({
				index: (cycle.index + 1) % SCENARIOS.length,
				version: cycle.version + 1,
			});
		}, SCENARIO_DURATION_MS);
		return () => window.clearTimeout(timer);
	}, [isPlaying, cycle]);

	const scenario = SCENARIOS[cycle.index];

	function selectScenario(index: number) {
		setCycle((current) => ({ index, version: current.version + 1 }));
	}

	return (
		<section
			ref={sectionRef}
			id="mcp"
			aria-labelledby="mcp-showcase-title"
			className="scroll-mt-6 py-10 sm:py-14"
		>
			<div className="mb-4 flex flex-wrap items-center justify-between gap-3">
				<div className="flex items-center gap-2.5">
					<h2 id="mcp-showcase-title" className="text-title-1-semibold">
						Connect with AI
					</h2>
					<Chip color="blue" variant="caption">
						Remote MCP
					</Chip>
				</div>
				<PillTabList aria-label="MCP prompt examples">
					{SCENARIOS.map((item, index) => (
						<PillTab
							key={item.id}
							variant="blue"
							icon={item.icon}
							isSelected={cycle.index === index}
							onSelect={() => selectScenario(index)}
						>
							{item.label}
						</PillTab>
					))}
				</PillTabList>
			</div>

			<div className="grid grid-cols-1 gap-3 md:grid-cols-12">
				<article className="flex flex-col justify-between gap-4 rounded-3xl border border-border-button-default bg-background-secondary-default/55 p-5 md:col-span-4">
					<div className="flex flex-col gap-2">
						<div className="flex items-center gap-2.5">
							<span className="grid size-8 shrink-0 place-items-center rounded-lg bg-linear-to-b from-accent-500 to-accent-600 text-text-white shadow-card">
								<RiSparklingLine aria-hidden className="size-4" />
							</span>
							<h3 className="text-body-semibold text-text-primary">
								Schedule SMS from your AI assistant
							</h3>
						</div>
						<p className="text-body-2-regular text-text-primary/80">
							Connect any MCP client with a personal API key.
						</p>
					</div>

					<McpJsonSnippet />

					<div className="flex flex-col gap-2">
						<span className="text-caption-1-medium text-text-primary/80">
							Works with any MCP-compatible AI agent
						</span>
						<div className="flex flex-wrap gap-1.5">
							{SUPPORTED_CLIENTS.map((client) => (
								<Chip key={client.name} color={client.color} variant="caption">
									{client.name}
								</Chip>
							))}
						</div>
					</div>
				</article>

				<article className="relative flex flex-col gap-3 overflow-hidden rounded-3xl border border-border-button-default bg-background-full p-4 shadow-xs sm:p-5 md:col-span-8">
					{isPlaying && (
						<div
							aria-hidden
							className="pointer-events-none absolute inset-x-6 bottom-0 h-0.5 overflow-hidden rounded-full bg-accent-500/15"
						>
							<motion.div
								key={cycle.version}
								className="h-full origin-left bg-linear-to-r from-accent-400 to-accent-600"
								initial={{ scaleX: 0 }}
								animate={{ scaleX: 1 }}
								transition={{
									duration: SCENARIO_DURATION_MS / 1000,
									ease: "linear",
								}}
							/>
						</div>
					)}

					<div className="flex items-center justify-between gap-2">
						<div className="flex items-center gap-2">
							<RiTerminalBoxLine
								aria-hidden
								className="size-4 text-foreground-icon-secondary"
							/>
							<span className="text-caption-1-semibold text-text-primary">
								AI Agent · Payra MCP
							</span>
						</div>
						<Chip color="lime" variant="caption">
							Connected
						</Chip>
					</div>

					<Divider />

					<AnimatePresence mode="wait" initial={false}>
						<motion.div
							key={scenario.id}
							initial={reducedMotion ? false : { opacity: 0, y: 6 }}
							animate={{ opacity: 1, y: 0 }}
							exit={reducedMotion ? undefined : { opacity: 0, y: -6 }}
							transition={{ duration: 0.14, ease: "easeOut" }}
							className="flex min-h-52 flex-1 flex-col justify-center gap-3 pb-1"
						>
							<motion.div
								initial={reducedMotion ? false : { opacity: 0, y: 5 }}
								animate={{ opacity: 1, y: 0 }}
								transition={{ duration: 0.16 }}
								className="flex justify-end"
							>
								<p className="max-w-md rounded-2xl rounded-ee-sm bg-accent-600 px-3.5 py-2.5 text-body-2-regular text-text-white shadow-xs">
									{scenario.prompt}
								</p>
							</motion.div>

							<div className="flex flex-col gap-1.5">
								{scenario.calls.map((call, index) => (
									<motion.div
										key={call.tool}
										initial={reducedMotion ? false : { opacity: 0, x: -5 }}
										animate={{ opacity: 1, x: 0 }}
										transition={{
											duration: 0.16,
											delay: reducedMotion ? 0 : 0.12 + index * 0.1,
										}}
										className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border-button-default/80 bg-background-secondary-default/70 px-3 py-2"
									>
										<div className="flex items-center gap-2">
											<RiCheckboxCircleFill
												aria-hidden
												className="size-4 shrink-0 text-lime-600"
											/>
											<code
												dir="ltr"
												className="font-mono text-caption-1-semibold text-text-primary"
											>
												payra · {call.tool}
											</code>
										</div>
										<span className="text-caption-1-regular text-text-secondary">
											{call.detail}
										</span>
									</motion.div>
								))}
							</div>

							<motion.div
								initial={reducedMotion ? false : { opacity: 0, y: 5 }}
								animate={{ opacity: 1, y: 0 }}
								transition={{
									duration: 0.18,
									delay: reducedMotion ? 0 : 0.32,
								}}
								className="flex flex-wrap items-end justify-between gap-2 rounded-2xl rounded-es-sm border border-border-button-default bg-background-secondary-default/55 px-3.5 py-2.5"
							>
								<p className="max-w-lg text-body-2-regular text-text-primary">
									{scenario.reply}
								</p>
								<Chip color="blue" variant="caption">
									{scenario.badge}
								</Chip>
							</motion.div>
						</motion.div>
					</AnimatePresence>
				</article>
			</div>
		</section>
	);
}

function McpJsonSnippet() {
	return (
		<pre
			dir="ltr"
			className="overflow-x-auto rounded-2xl border border-border-button-default bg-background-full px-3.5 py-2.5 font-mono text-caption-2-regular leading-relaxed text-text-tertiary"
		>
			<code>
				{"{\n  "}
				<span className="text-status-blue-text">"mcpServers"</span>
				{": {\n    "}
				<span className="text-status-purple-text">"payra"</span>
				{": {\n      "}
				<span className="text-status-blue-text">"url"</span>
				{": "}
				<span className="text-status-lime-text">
					"https://api.payra.app/mcp"
				</span>
				{",\n      "}
				<span className="text-status-blue-text">"headers"</span>
				{": {\n        "}
				<span className="text-status-blue-text">"Authorization"</span>
				{": "}
				<span className="text-status-orange-text">"Bearer payra_…"</span>
				{"\n      }\n    }\n  }\n}"}
			</code>
		</pre>
	);
}
