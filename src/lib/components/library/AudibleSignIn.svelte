<script lang="ts">
	import ExternalLink from "@lucide/svelte/icons/external-link";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import LogIn from "@lucide/svelte/icons/log-in";
	import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
	import { MARKETPLACES, marketplaceLabel } from "#lib/audible";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import * as Select from "#lib/components/ui/select";
	import { platform } from "#lib/platform";
	import { audible } from "#lib/stores/audible.svelte";

	let { variant = "default" }: { variant?: "default" | "outline" } = $props();

	let chosen = $state<string | null>(null);
	let pasted = $state("");

	const existing = $derived(audible.status.accounts[0]?.locale.replace(/^pre-amazon - /, ""));
	const locale = $derived(chosen ?? (MARKETPLACES.some((m) => m.key === existing) ? existing! : "us"));
	const login = $derived(audible.login);
	const busy = $derived(login !== null);

	$effect(() => {
		if (!login) pasted = "";
	});

	function finish(e: SubmitEvent) {
		e.preventDefault();
		if (pasted.trim()) void audible.finishSignIn(pasted);
	}
</script>

<div class="space-y-2">
	{#if login && (login.phase === "paste" || (login.phase === "finishing" && !platform.caps.nativePickers))}
		<form class="space-y-2 rounded-md border px-3 py-2.5" onsubmit={finish}>
			<h4 class="text-sm font-medium">Sign in to Audible ({marketplaceLabel(locale)})</h4>
			<ol class="list-decimal space-y-1 pl-5 text-[13px] text-muted-foreground">
				<li>Sign in to Amazon in the tab that opened.</li>
				<li>Afterwards Amazon shows a page saying it can't be found. That's expected.</li>
				<li>Copy that page's full address from the address bar and paste it here.</li>
			</ol>
			{#if login.blocked}
				<p class="flex items-start gap-1.5 text-[13px]">
					<TriangleAlert class="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
					<span>
						Your browser blocked the new tab.
						<a class="inline-flex items-center gap-1 underline underline-offset-2" href={login.url} target="_blank" rel="noopener noreferrer">
							Open the Amazon sign-in page<ExternalLink class="size-3" />
						</a>
					</span>
				</p>
			{/if}
			<Input bind:value={pasted} placeholder="https://www.audible.com/ap/maplanding?…" aria-label="Address of the page Amazon showed" spellcheck={false} autocomplete="off" />
			<div class="flex flex-wrap gap-2">
				<Button type="submit" size="sm" disabled={!pasted.trim() || login.phase === "finishing"}>
					{#if login.phase === "finishing"}<LoaderCircle class="animate-spin" />{/if}Finish sign-in
				</Button>
				<Button type="button" size="sm" variant="ghost" disabled={login.phase === "finishing"} onclick={() => audible.cancelSignIn()}>Cancel</Button>
			</div>
		</form>
	{:else}
		<div class="flex flex-wrap items-center gap-2">
			<Select.Root type="single" value={locale} onValueChange={(v) => (chosen = v)} disabled={busy}>
				<Select.Trigger class="w-60" size="sm" aria-label="Audible marketplace">
					<span class="truncate">{marketplaceLabel(locale)}</span>
				</Select.Trigger>
				<Select.Content>
					{#each MARKETPLACES as m (m.key)}
						<Select.Item value={m.key} label={marketplaceLabel(m.key)}>{marketplaceLabel(m.key)}</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
			<Button size="sm" variant={variant} disabled={busy} onclick={() => audible.signIn(locale)}>
				{#if busy}<LoaderCircle class="animate-spin" />{:else}<LogIn />{/if}Sign in to Audible
			</Button>
		</div>
		{#if login?.phase === "window"}
			<p class="text-xs text-muted-foreground">Finish signing in to Amazon in the window that opened. Close that window to cancel.</p>
		{:else if login?.phase === "finishing"}
			<p class="text-xs text-muted-foreground">Finishing sign-in…</p>
		{/if}
	{/if}
	{#if audible.loginError}
		<p class="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">
			<TriangleAlert class="mt-0.5 size-4 shrink-0" />
			{audible.loginError}
		</p>
	{/if}
</div>
