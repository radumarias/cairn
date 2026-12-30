import { Chat } from "../../lib/chat";

/** The conversation of the Ask view. It outlives the view, so looking at a cited node and coming back loses nothing. */
export const conversation = new Chat();
