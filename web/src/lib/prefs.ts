// UI-only preferences, kept in the browser like the period and account choice.
const REMIND_KEY = 'tj.remindUnjournaled'

export const remindUnjournaled = () => localStorage.getItem(REMIND_KEY) !== '0'
export const setRemindUnjournaled = (on: boolean) => localStorage.setItem(REMIND_KEY, on ? '1' : '0')
