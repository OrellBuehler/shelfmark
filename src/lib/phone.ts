import { MediaQuery } from "svelte/reactivity";

export const phone = new MediaQuery("(width < 48rem) or ((height < 32rem) and (pointer: coarse))");
