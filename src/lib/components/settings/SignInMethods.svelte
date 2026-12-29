<script lang="ts">
	import Copy from "@lucide/svelte/icons/copy";
	import Download from "@lucide/svelte/icons/download";
	import KeyRound from "@lucide/svelte/icons/key-round";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Trash from "@lucide/svelte/icons/trash";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { renderSVG } from "uqr";
	import { accounts, type AuthenticatorSetup, type Passkey, type SignInMethods } from "#lib/accounts";
	import { Badge } from "#lib/components/ui/badge";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { errorMessage, formatDateTime, plural } from "#lib/format";
	import { passkeysWork } from "#lib/passkeys";
	import { session } from "#lib/platform/session.svelte";

	type Step = "start" | "renew" | "remove" | "passkey";

	const STEPS: Record<Step, { about: string; button: string }> = {
		start: { about: "Confirm that it is you to turn two-factor authentication on.", button: "Continue" },
		renew: { about: "The recovery codes you have now stop working.", button: "Make new codes" },
		remove: { about: "Your password alone is enough to sign in after this.", button: "Turn off" },
		passkey: { about: "Your browser then asks where to keep the passkey.", button: "Add passkey" }
	};

	let methods = $state.raw<SignInMethods | null>(null);
	let loadError = $state("");
	let step = $state<Step | null>(null);
	let password = $state("");
	let name = $state("");
	let code = $state("");
	let error = $state("");
	let busy = $state(false);
	let setup = $state.raw<AuthenticatorSetup | null>(null);
	let codes = $state.raw<string[] | null>(null);
	let removing = $state<number | null>(null);

	onMount(() => void load());

	async function load() {
		loadError = "";
		try {
			methods = await accounts.signInMethods();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}

	async function run(work: () => Promise<void>) {
		if (busy) return;
		busy = true;
		error = "";
		try {
			await work();
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
		}
	}

	function open(next: Step | null) {
		step = next;
		setup = codes = null;
		password = name = code = error = "";
	}

	function confirm(e: SubmitEvent) {
		e.preventDefault();
		void run(async () => {
			if (step === "start") {
				const made = await accounts.startTwoFactor(password);
				open(null);
				setup = made;
			} else if (step === "renew") {
				const made = await accounts.renewRecoveryCodes(password);
				open(null);
				codes = made;
			} else if (step === "remove") {
				await accounts.removeTwoFactor(password);
				open(null);
				toast.success("Two-factor authentication is off");
			} else {
				if (!(await accounts.addPasskey(name.trim(), password))) return;
				open(null);
				toast.success("Passkey added");
			}
			await load();
		});
	}

	function finish(e: SubmitEvent) {
		e.preventDefault();
		void run(async () => {
			const made = await accounts.confirmTwoFactor(code.trim());
			open(null);
			codes = made;
			await load();
		});
	}

	function remove(p: Passkey) {
		removing = null;
		void run(async () => {
			await accounts.removePasskey(p.id);
			await load();
		});
	}

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			toast.success("Copied");
		} catch {
			toast.error("Could not copy");
		}
	}

	function download(codes: string[]) {
		const text = `Shelfmark recovery codes for ${session.user?.name} on ${location.host}\nEach code works once.\n\n${codes.join("\n")}\n`;
		const link = document.createElement("a");
		link.href = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
		link.download = "shelfmark-recovery-codes.txt";
		link.click();
		setTimeout(() => URL.revokeObjectURL(link.href), 1000);
	}

	function when(ms: number) {
		return formatDateTime(new Date(ms).toISOString());
	}
</script>

{#snippet passwordForm(current: Step)}
	<form class="grid max-w-md gap-3 rounded-2xl bg-card p-4" onsubmit={confirm}>
		{#if current === "passkey"}
			<div class="grid gap-2">
				<Label for="method-name">Name</Label>
				<Input id="method-name" autocomplete="off" placeholder="My phone" bind:value={name} />
			</div>
		{/if}
		<div class="grid gap-2">
			<Label for="method-password">Your password</Label>
			<Input
				id="method-password"
				type="password"
				autocomplete="current-password"
				bind:value={password}
				aria-invalid={!!error}
				aria-describedby="method-about"
				{@attach (node) => {
					if (current !== "passkey") node.focus();
				}}
			/>
			<p id="method-about" class="text-xs text-muted-foreground">{STEPS[current].about}</p>
		</div>
		{#if error}
			<p class="text-[13px] text-destructive" role="alert">{error}</p>
		{/if}
		<div class="flex gap-2">
			<Button type="submit" size="sm" disabled={busy || !password || (current === "passkey" && !name.trim())}>
				{#if busy}<LoaderCircle class="animate-spin" />{/if}
				{STEPS[current].button}
			</Button>
			<Button type="button" size="sm" variant="ghost" disabled={busy} onclick={() => open(null)}>Cancel</Button>
		</div>
	</form>
{/snippet}

<section class="space-y-3" aria-labelledby="account-two-factor">
	<div>
		<div class="flex items-center gap-2">
			<h3 id="account-two-factor" class="text-base font-semibold">Two-factor authentication</h3>
			{#if methods?.twoFactor}<Badge variant="secondary">On</Badge>{/if}
		</div>
		<p class="mt-1 text-[13px] text-muted-foreground">
			{#if methods?.twoFactor}
				Signing in with your password also needs a code from your authenticator app. You have {plural(methods.recoveryCodes, "recovery code")} left. In
				audiobook apps, type the 6-digit code right behind your password.
			{:else}
				Ask for a code from an authenticator app on your phone when you sign in with your password.
			{/if}
		</p>
	</div>

	{#if loadError}
		<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
	{:else if !methods}
		<div class="h-9 max-w-md animate-pulse rounded-xl bg-muted"></div>
	{:else if setup}
		<form
			class="max-w-md space-y-4 rounded-2xl bg-card p-4 text-[13px]"
			onsubmit={finish}
			{@attach (node) => node.scrollIntoView({ block: "nearest" })}
		>
			<p>Scan this with an authenticator app, such as the one built into your password manager or phone.</p>
			<div class="size-44 overflow-hidden rounded-lg [&>svg]:size-full" role="img" aria-label="QR code for your authenticator app">
				{@html renderSVG(setup.uri, { border: 3 })}
			</div>
			<div class="space-y-1.5">
				<p class="text-muted-foreground">Or type in this key:</p>
				<div class="flex flex-wrap items-center gap-2">
					<code class="rounded bg-muted px-2 py-1 font-mono text-xs break-all select-all">{setup.secret}</code>
					<Button type="button" size="xs" variant="outline" onclick={() => copy(setup!.secret)}><Copy />Copy</Button>
					<Button size="xs" variant="outline" href={setup.uri}>Open in app</Button>
				</div>
			</div>
			<div class="grid gap-2">
				<Label for="method-code">Code from the app</Label>
				<Input
					id="method-code"
					autocomplete="one-time-code"
					inputmode="numeric"
					placeholder="000000"
					bind:value={code}
					aria-invalid={!!error}
				/>
			</div>
			{#if error}
				<p class="text-destructive" role="alert">{error}</p>
			{/if}
			<div class="flex gap-2">
				<Button type="submit" size="sm" disabled={busy || !code.trim()}>
					{#if busy}<LoaderCircle class="animate-spin" />{/if}
					Turn on
				</Button>
				<Button type="button" size="sm" variant="ghost" disabled={busy} onclick={() => open(null)}>Cancel</Button>
			</div>
		</form>
	{:else if codes}
		{@const made = codes}
		<div
			class="max-w-md space-y-3 rounded-2xl border border-primary bg-card p-4 text-[13px]"
			role="status"
			{@attach (node) => node.scrollIntoView({ block: "nearest" })}
		>
			<p class="font-medium">Save these recovery codes. They are shown only now.</p>
			<p class="text-muted-foreground">Each one signs you in once when you don't have your authenticator app.</p>
			<ul class="grid grid-cols-2 gap-x-4 gap-y-1 rounded bg-muted px-3 py-2 font-mono text-sm select-all">
				{#each made as c (c)}<li>{c}</li>{/each}
			</ul>
			<div class="flex flex-wrap gap-2">
				<Button size="xs" variant="outline" onclick={() => copy(made.join("\n"))}><Copy />Copy</Button>
				<Button size="xs" variant="outline" onclick={() => download(made)}><Download />Download</Button>
				<Button size="xs" variant="ghost" onclick={() => (codes = null)}>Done</Button>
			</div>
		</div>
	{:else if step && step !== "passkey"}
		{@render passwordForm(step)}
	{:else if methods.twoFactor}
		<div class="flex flex-wrap gap-2">
			<Button size="sm" variant="outline" onclick={() => open("renew")}>New recovery codes</Button>
			<Button size="sm" variant="outline" onclick={() => open("remove")}>Turn off</Button>
		</div>
	{:else}
		<Button size="sm" onclick={() => open("start")}>Turn on</Button>
	{/if}
</section>

{#if methods}
	<section class="space-y-3" aria-labelledby="account-passkeys">
		<div>
			<h3 id="account-passkeys" class="text-base font-semibold">Passkeys</h3>
			<p class="mt-1 text-[13px] text-muted-foreground">Sign in with your fingerprint, face or device PIN, without a password or a code.</p>
		</div>
		{#if methods.passkeys.length}
			<ul class="space-y-2">
				{#each methods.passkeys as p (p.id)}
					<li class="flex flex-wrap items-center gap-3 rounded-xl bg-card px-4 py-3">
						<div class="min-w-0 flex-1">
							<p class="truncate text-sm font-medium">{p.name}</p>
							<p class="mt-0.5 text-xs text-muted-foreground">
								Added {when(p.created)} · {p.lastUsed ? `last used ${when(p.lastUsed)}` : "never used"}{#if p.site !== location.hostname}{" · "}works only on {p.site}{/if}
							</p>
						</div>
						{#if removing === p.id}
							<span class="text-xs">Remove? You can't sign in with it any more.</span>
							<Button size="xs" variant="ghost" onclick={() => (removing = null)}>Cancel</Button>
							<Button size="xs" variant="destructive" onclick={() => remove(p)}>Remove</Button>
						{:else}
							<Button size="icon-xs" variant="ghost" aria-label="Remove {p.name}" title="Remove" disabled={busy} onclick={() => (removing = p.id)}>
								<Trash />
							</Button>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
		{#if error && !step && !setup}
			<p class="text-[13px] text-destructive" role="alert">{error}</p>
		{/if}
		{#if step === "passkey"}
			{@render passwordForm(step)}
		{:else if passkeysWork}
			<Button size="sm" variant="outline" onclick={() => open("passkey")}><KeyRound />Add a passkey</Button>
		{:else}
			<p class="text-[13px] text-muted-foreground">To add one, open Shelfmark over HTTPS and with its domain name.</p>
		{/if}
	</section>
{/if}
