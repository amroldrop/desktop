import React from "react";

interface DropLinkLogoProps {
  className?: string;
}

export const DropLinkLogo: React.FC<DropLinkLogoProps> = ({ className = "h-8 w-8" }) => {
  return (
    <svg
      viewBox="0 0 36 36"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
      aria-hidden="true"
    >
      <rect
        x="2"
        y="2"
        width="32"
        height="32"
        rx="9"
        className="fill-accent/10 stroke-accent/25"
        strokeWidth="1.25"
      />
      <path
        d="M18 7.5C18 7.5 11.5 14.3 11.5 19.2C11.5 22.8 14.4 25.7 18 25.7C21.6 25.7 24.5 22.8 24.5 19.2C24.5 14.3 18 7.5 18 7.5Z"
        className="fill-accent/15 stroke-accent"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        d="M14.75 19.5L17.25 17M18.75 21.5L21.25 19"
        className="stroke-accent"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
      <path
        d="M16.2 18L19.8 20.5"
        className="stroke-accent"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
    </svg>
  );
};
