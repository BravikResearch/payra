import {
	RiAddLine,
	RiDeleteBinLine,
	RiFileCopyLine,
	RiSparklingLine,
} from "@remixicon/react";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import { Divider } from "@/components/base/divider/divider";
import { toast } from "@/components/base/toast/toast";
import { cx } from "@/utils/cx";

const DEMO_KEYS = [
	{
		id: "demo-claude",
		name: "Claude Desktop",
		prefix: "payra_9c4f1a",
		meta: "Created Dec 12 · Last used 5 min ago",
	},
	{
		id: "demo-cursor",
		name: "Cursor",
		prefix: "payra_2b7e80",
		meta: "Created Dec 14 · Last used 2 hours ago",
	},
] as const;

const DEMO_MCP_URL = "https://api.payra.app/mcp";
const DEMO_MCP_SNIPPET = `{
  "mcpServers": {
    "payra": {
      "url": "${DEMO_MCP_URL}",
      "headers": {
        "Authorization": "Bearer YOUR_PAYRA_API_KEY"
      }
    }
  }
}`;

/** Static preview of the Connect with AI page inside the landing page workspace demo. */
export function DemoConnectAiPreview({
	className,
}: {
	readonly className?: string;
}) {
	return (
		<div className={cx("flex flex-col gap-4", className)}>
			<header className="flex flex-col gap-1">
				<h3 className="text-title-3-medium text-text-primary">
					Connect with AI
				</h3>
				<p className="text-body-2-regular text-text-secondary">
					Create personal API keys so Claude, Gemini, or Cursor can schedule SMS
					over MCP.
				</p>
			</header>

			<div className="flex flex-col gap-3 rounded-2xl border border-border-button-default bg-background-full p-4">
				<div className="flex flex-wrap items-center justify-between gap-2">
					<div className="flex items-center gap-2">
						<span className="text-body-semibold text-text-primary">
							API Keys
						</span>
						<Chip color="neutral" variant="caption">
							2 / 10
						</Chip>
					</div>
					<Button
						type="button"
						variant="primary"
						size="small"
						leadingIcon={RiAddLine}
						onClick={() =>
							toast.info("Sample preview", {
								description: "Sign in to create live Payra API keys.",
							})
						}
					>
						Create API key
					</Button>
				</div>

				<Divider />

				<ul className="flex flex-col divide-y divide-separator-border">
					{DEMO_KEYS.map((item) => (
						<li
							key={item.id}
							className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-0 last:pb-0"
						>
							<div className="flex min-w-0 flex-col gap-0.5">
								<div className="flex flex-wrap items-center gap-2">
									<span className="text-body-2-medium text-text-primary">
										{item.name}
									</span>
									<code
										dir="ltr"
										className="rounded-md border border-border-button-default bg-background-secondary-default px-1.5 py-0.5 font-mono text-caption-2-regular text-text-secondary"
									>
										{item.prefix}…
									</code>
								</div>
								<p className="text-caption-1-regular text-text-tertiary">
									{item.meta}
								</p>
							</div>
							<Button
								type="button"
								variant="ghost"
								size="xs"
								leadingIcon={RiDeleteBinLine}
								onClick={() =>
									toast.info("Sample preview", {
										description: "Sign in to manage or revoke live keys.",
									})
								}
							>
								Revoke
							</Button>
						</li>
					))}
				</ul>
			</div>

			<div className="flex flex-col gap-3 rounded-2xl border border-border-button-default bg-background-secondary-default/70 p-4">
				<div className="flex items-center justify-between gap-2">
					<div className="flex items-center gap-2">
						<RiSparklingLine
							aria-hidden
							className="size-4 text-foreground-icon-secondary"
						/>
						<span className="text-body-semibold text-text-primary">
							MCP Server Setup
						</span>
					</div>
					<Button
						type="button"
						variant="ghost"
						size="xs"
						leadingIcon={RiFileCopyLine}
						onClick={() =>
							toast.success("Sample config copied", {
								description: "Use your real key after signing in.",
							})
						}
					>
						Copy JSON
					</Button>
				</div>
				<pre
					dir="ltr"
					className="overflow-x-auto rounded-xl border border-border-button-default bg-background-full p-3 font-mono text-caption-1-regular text-text-secondary"
				>
					{DEMO_MCP_SNIPPET}
				</pre>
			</div>
		</div>
	);
}
