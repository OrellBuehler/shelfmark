<script lang="ts" module>
	let request = $state<{ title: string; resolve: (path: string | null) => void } | null>(null);

	export function browseFolder(title: string) {
		request?.resolve(null);
		return new Promise<string | null>((resolve) => (request = { title, resolve }));
	}
</script>

<script lang="ts">
	import ArrowUp from "@lucide/svelte/icons/arrow-up";
	import ChevronRight from "@lucide/svelte/icons/chevron-right";
	import Folder from "@lucide/svelte/icons/folder";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import { untrack } from "svelte";
	import { api, type DirListing } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { errorMessage } from "#lib/format";

	let listing = $state.raw<DirListing | null>(null);
	let top = $state(true);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let token = 0;

	$effect(() => {
		if (request) untrack(() => void browse());
	});

	async function browse(path?: string) {
		const mine = ++token;
		loading = true;
		error = null;
		try {
			const next = await api.browseDirs(path);
			if (mine !== token) return;
			listing = next;
			top = path === undefined;
		} catch (e) {
			if (mine === token) error = errorMessage(e);
		} finally {
			if (mine === token) loading = false;
		}
	}

	function up() {
		if (listing?.parent) void browse(listing.parent);
		else void browse();
	}

	function finish(path: string | null) {
		request?.resolve(path);
		request = null;
		listing = null;
		top = true;
	}
</script>

{#if request}
	<Dialog.Root open onOpenChange={(o) => !o && finish(null)}>
		<Dialog.Content class="flex max-h-[min(80dvh,640px)] flex-col gap-4 sm:max-w-lg">
			<Dialog.Header>
				<Dialog.Title>{request.title}</Dialog.Title>
				<Dialog.Description>Folders on the Shelfmark server.</Dialog.Description>
			</Dialog.Header>
			<div class="flex items-center gap-2">
				<Button variant="outline" size="icon-sm" aria-label="Up one folder" title="Up one folder" disabled={top || loading} onclick={up}>
					<ArrowUp />
				</Button>
				<span class="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground" title={listing?.path}>
					{top ? "Available folders" : listing?.path}
				</span>
			</div>
			<div class="thin-scroll -mx-2 min-h-48 flex-1 overflow-y-auto">
				{#if error}
					<p class="px-2 py-10 text-center text-sm text-destructive">{error}</p>
				{:else if !listing}
					<div class="flex h-48 items-center justify-center text-muted-foreground"><LoaderCircle class="animate-spin" /></div>
				{:else if !listing.dirs.length}
					<p class="px-2 py-10 text-center text-sm text-muted-foreground">No folders here</p>
				{:else}
					<ul>
						{#each listing.dirs as d (d.path)}
							<li>
								<button
									type="button"
									class="flex w-full items-center gap-3 rounded-md px-2 py-1.5 text-left outline-none hover:bg-accent focus-visible:bg-accent disabled:opacity-50"
									disabled={loading}
									onclick={() => browse(d.path)}
								>
									<Folder class="size-4 shrink-0 text-primary" />
									<span class="min-w-0 flex-1 truncate text-sm" title={d.path}>{d.name}</span>
									<ChevronRight class="size-4 shrink-0 text-muted-foreground" />
								</button>
							</li>
						{/each}
					</ul>
				{/if}
			</div>
			<Dialog.Footer>
				<Button variant="outline" onclick={() => finish(null)}>Cancel</Button>
				<Button disabled={top || loading || !listing} onclick={() => listing && finish(listing.path)}>Choose this folder</Button>
			</Dialog.Footer>
		</Dialog.Content>
	</Dialog.Root>
{/if}
